use crate::{Result, stack::Engine};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

pub fn settings(root: &Path, docroot: &str, engine: Engine) -> Result<()> {
    setup(root, docroot, engine, false)
}

pub fn configure(root: &Path, docroot: &str, engine: Engine) -> Result<()> {
    setup(root, docroot, engine, true)
}

fn setup(root: &Path, docroot: &str, engine: Engine, auto: bool) -> Result<()> {
    let dir = root.join(docroot).join("sites/default").canonicalize()?;
    if !dir.starts_with(root) {
        return Err("Drupal settings directory points outside the project".into());
    }
    let source = dir.join("settings.php");
    if source.is_symlink() {
        return Err("Refusing a symlinked settings.php".into());
    }
    let path = dir.join("settings.local.php");
    if auto && (path.exists() || path.is_symlink()) {
        println!("Keeping existing settings.local.php. Check its database connection.");
        return Ok(());
    }
    let main = fs::read_to_string(&source)?;
    let included = main.lines().any(|l| {
        let line = l.trim_start();
        (line.starts_with("include") || line.starts_with("require"))
            && line.contains("settings.local.php")
    });
    let append = !included
        && auto
        && root.join(".ddev/config.yaml").is_file()
        && main.trim_start().starts_with("<?php")
        && !main.contains("?>")
        && main.contains("settings.ddev.php")
        && !main.lines().any(|line| {
            let line = line.trim_start();
            !line.starts_with(['#', '*'])
                && !line.starts_with("//")
                && line.contains("settings.local.php")
        });
    if !included && !append {
        return Err(format!(
            "No active settings.local.php include found in {docroot}/sites/default/settings.php"
        )
        .into());
    }
    let mut random = [0u8; 32];
    File::open("/dev/urandom")?.read_exact(&mut random)?;
    let salt: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let (driver, database, port) = match engine {
        Engine::Maria | Engine::MySql => ("mysql", "db", "3306"),
        Engine::Postgres => ("pgsql", "db", "5432"),
        Engine::Sqlite => ("sqlite", "/home/dev/db.sqlite", ""),
    };
    let php = include_str!("../runtime/settings.local.php")
        .replace("@SALT@", &salt)
        .replace("@DRIVER@", driver)
        .replace("@DATABASE@", database)
        .replace("@PORT@", port);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| {
            format!(
                "Cannot create {} ({e}). Existing settings are never overwritten.",
                path.display()
            )
        })?;
    if let Err(error) = (|| -> Result<()> {
        file.write_all(php.as_bytes())?;
        if append {
            let mut settings = OpenOptions::new().append(true).open(&source)?;
            settings.write_all(
                br#"
// Local mdev database settings.
if (is_file('/usr/local/bin/mdev-boot') && is_readable(__DIR__ . '/settings.local.php')) {
  require __DIR__ . '/settings.local.php';
}
"#,
            )?;
            println!(
                "Appended an mdev-only include to {}. Review the change before committing.",
                source.display()
            );
        }
        Ok(())
    })() {
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    println!(
        "Created {}. Keep this file out of version control.",
        path.display()
    );
    Ok(())
}

pub fn check(p: &crate::project::Project, id: &str, public_port: Option<u16>) {
    let root = p.root.join(&p.docroot);
    if !root.join("index.php").is_file() {
        eprintln!(
            "No {}/index.php yet. Install the project files before opening the site.",
            p.docroot
        );
        return;
    }
    let mut curl = std::process::Command::new("/usr/bin/curl");
    curl.args([
        "-q",
        "--noproxy",
        "*",
        "--silent",
        "--show-error",
        "--max-time",
        "10",
        "--retry",
        "2",
        "--retry-connrefused",
        "--output",
        "/dev/null",
        "--write-out",
        "%{http_code} %{redirect_url}",
    ]);
    let url = if let Some(port) = public_port {
        curl.args([
            "--resolve",
            &format!("{}.localhost:{port}:127.0.0.1", p.name),
        ]);
        format!("https://{}.localhost:{port}/", p.name)
    } else {
        format!("http://127.0.0.1:{}/", p.port)
    };
    match curl.arg(&url).output() {
        Ok(out) if out.status.success() => {
            let response = String::from_utf8_lossy(&out.stdout);
            let message = diagnosis(&response);
            if response.starts_with('2') {
                println!("{message}");
            } else {
                eprintln!("{message}");
                if root.join("core/lib/Drupal.php").is_file()
                    && matches!(p.stack.engine, Engine::Maria | Engine::MySql)
                    && let Ok(count) = crate::migrate::table_count(id, p)
                {
                    if count == 0 {
                        eprintln!(
                            "The mdev database is empty. For an existing site, run mdev migrate ddev or mdev import-db FILE."
                        );
                    } else {
                        eprintln!(
                            "The mdev database contains {count} tables. Check Drupal settings before importing anything."
                        );
                    }
                }
            }
        }
        Ok(out) => eprintln!(
            "Could not verify {url} ({}). Check the local certificate and container logs.",
            out.status
        ),
        Err(e) => eprintln!("Could not verify {url}: {e}"),
    }
}

fn diagnosis(response: &str) -> String {
    let (code, location) = response.split_once(' ').unwrap_or(("unknown", ""));
    if code.starts_with('3')
        && location
            .split(['?', '#'])
            .next()
            .unwrap_or("")
            .ends_with("/core/install.php")
    {
        return "Drupal redirected to its installer. Check settings.local.php and the database before installing Drupal.".into();
    }
    match code.as_bytes().first() {
        Some(b'2') => format!("Homepage responded with HTTP {code}."),
        Some(b'3') => format!("Homepage redirected (HTTP {code}). Destination not checked."),
        _ => format!(
            "Homepage failed (HTTP {code}). Check container logs and Drupal database settings."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::diagnosis;
    #[test]
    fn homepage_results() {
        assert!(
            diagnosis("302 https://example.localhost:8443/core/install.php?lang=en")
                .contains("installer")
        );
        assert!(diagnosis("200 ").contains("responded"));
        assert!(diagnosis("301 /en").contains("redirected"));
        assert!(diagnosis("502 ").contains("failed"));
    }
}
