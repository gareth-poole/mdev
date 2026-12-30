use super::{CONFIG, Result, Server, port, server, stack::Stack};
use std::{
    env,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

pub struct Project {
    pub stack: Stack,
    pub root: PathBuf,
    pub docroot: String,
    pub server: Server,
    pub port: u16,
    pub performance: bool,
    pub router: bool,
    pub https: Option<u16>,
    pub name: String,
}

fn slug(value: &str) -> String {
    let s: String = value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(58)
        .collect();
    let s = s.trim_matches('-');
    if s.is_empty() {
        "drupal".into()
    } else {
        s.into()
    }
}

fn default_name(root: &Path) -> String {
    slug(&root.file_name().unwrap_or_default().to_string_lossy())
}

fn ddev(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter(|l| !l.starts_with(char::is_whitespace))
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            let value = v.split('#').next()?.trim().trim_matches(['\'', '"']);
            (k == key && !value.is_empty()).then(|| value.to_string())
        })
}

// mdev only accepts scalar settings and one nested database mapping.
// In DDEV files skip unrelated sections, including hooks and add-ons.
pub(crate) fn fields(text: &str, ddev: bool) -> Result<std::collections::HashMap<&str, &str>> {
    let mut values = std::collections::HashMap::new();
    let mut database = false;
    let mut declared = false;
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap().trim_end();
        if line.is_empty() {
            continue;
        }
        let nested = line.starts_with(char::is_whitespace);
        if !nested {
            database = false;
        }
        if ddev && nested && !database {
            continue;
        }
        let Some((k, v)) = line.trim_start().split_once(':') else {
            if ddev && !nested {
                continue;
            }
            return Err("Expected key: value in configuration".into());
        };
        let key = match (nested, database, k) {
            (false, _, "database") => {
                if declared || !v.trim().is_empty() {
                    return Err("Expected one nested database mapping".into());
                }
                declared = true;
                database = true;
                continue;
            }
            (true, true, "type" | "version") => k,
            (false, _, "php_version") => k,
            _ if ddev => continue,
            (
                false,
                _,
                "port" | "server" | "performance" | "https" | "name" | "docroot" | "router",
            ) => k,
            _ => return Err(format!("Unexpected setting: {k}").into()),
        };
        let val = v.trim();
        let val = if val.starts_with(['\'', '"']) {
            val[1..]
                .strip_suffix(&val[..1])
                .ok_or("Unmatched quote in configuration")?
        } else {
            val
        };
        if val.is_empty() || values.insert(key, val).is_some() {
            return Err(format!("Empty or duplicate setting: {key}").into());
        }
    }
    if declared && !values.contains_key("type") {
        return Err("database.type is required".into());
    }
    Ok(values)
}

fn stack(values: &std::collections::HashMap<&str, &str>) -> Result<Stack> {
    Stack::parse(
        values.get("php_version").copied(),
        values.get("type").copied(),
        values.get("version").copied(),
    )
}

fn composer(key: &str) -> Option<String> {
    let out = Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-", "composer.json"])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn docroot(root: &Path, raw: &str) -> Result<String> {
    let dir = raw.strip_prefix("./").unwrap_or(raw).trim_end_matches('/');
    if !dir.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        || !dir
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
        || dir.eq_ignore_ascii_case("vendor")
    {
        return Err("Use a single project subdirectory for docroot, e.g. public or web".into());
    }
    let path = root.join(dir);
    if path.is_symlink() || (path.exists() && !path.is_dir()) {
        return Err(format!("Document root {dir} must be a real directory").into());
    }
    Ok(dir.to_owned())
}

// Stable candidates reduce collisions between projects initialized before either starts.
fn available(root: &Path, offset: u16, exclude: Option<u16>) -> Result<u16> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    root.hash(&mut hash);
    for i in 0..256 {
        let port = 20000 + 2 * ((hash.finish() % 12000) as u16 + i) + offset;
        if Some(port) != exclude && std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return Ok(port);
        }
    }
    Err("Cannot allocate a port for this project".into())
}

pub fn init(args: &[String]) -> Result<()> {
    let root = env::current_dir()?;
    let config = match fs::read_to_string(".ddev/config.yaml") {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let mut versions = fields(&config, true)?;
    let mut auto_settings = true;
    let mut performance = false;
    let mut router = false;
    let mut https = None;
    let mut requested = None;
    let mut positional = vec![];
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        match arg {
            "--docroot" => requested = Some(iter.next().ok_or("Usage: --docroot DIR")?.to_owned()),
            _ if arg.starts_with("--docroot=") => {
                requested = Some(arg["--docroot=".len()..].to_owned())
            }
            "--php" => {
                versions.insert("php_version", iter.next().ok_or("Usage: --php VERSION")?);
            }
            "--database" => {
                let (engine, version) = iter
                    .next()
                    .and_then(|s| s.split_once(':'))
                    .ok_or("Usage: --database TYPE:VERSION")?;
                versions.insert("type", engine);
                versions.insert("version", version);
            }
            "--router" => router = true,
            "--no-settings" => auto_settings = false,
            "--performance" => performance = true,
            "--https" => https = Some(port(iter.next().ok_or("Usage: --https PORT")?)?),
            _ if arg.starts_with('-') || positional.len() >= 2 => {
                return Err(
                    "Usage: mdev init [port] [server] [--docroot DIR] [--router] [--performance] [--https PORT]".into(),
                );
            }
            _ => positional.push(arg),
        }
    }
    if positional.len() == 1 && server(positional[0]).is_ok() {
        positional.insert(0, "");
    }
    let requested_port = positional
        .first()
        .copied()
        .filter(|s| !s.is_empty())
        .map(port)
        .transpose()?;
    let n = if router {
        let http = match requested_port {
            Some(n) => n,
            None => available(&root, 0, https)?,
        };
        if https.is_none() {
            https = Some(available(&root, 1, Some(http))?);
        }
        http
    } else {
        requested_port.unwrap_or(8080)
    };
    if https == Some(n) {
        return Err("Choose different HTTP and HTTPS ports".into());
    }
    let fallback = match ddev(&config, "webserver_type").as_deref() {
        Some("nginx-fpm") => "nginx",
        Some("apache-fpm") => "apache",
        _ => "apache",
    };
    let backend = server(positional.get(1).copied().unwrap_or(fallback))?;
    let name = ddev(&config, "name")
        .map(|s| slug(&s))
        .unwrap_or_else(|| default_name(&root));
    let mut contents = format!("port: {n}\nserver: {}\n", backend.name);
    let selected = requested
        .or_else(|| ddev(&config, "docroot"))
        .or_else(|| composer("extra.drupal-scaffold.locations.web-root"));
    let dir = docroot(&root, selected.as_deref().unwrap_or("web"))?;
    if selected.is_some() {
        contents.push_str(&format!("docroot: {dir}\n"));
    }
    if root.join("composer.json").exists() {
        let req = Command::new("/usr/bin/plutil")
            .args(["-extract", "require", "json", "-o", "-", "composer.json"])
            .output()?;
        let packages = String::from_utf8_lossy(&req.stdout);
        if packages.contains("drupal/core") || packages.contains("drupal\\/core") {
            println!("Detected Drupal ({dir}/).");
        } else if packages.contains("craftcms") {
            return Err("Craft CMS detected. This release supports Drupal only.".into());
        }
    }
    if !config.is_empty() || https.is_some() {
        contents.push_str(&format!("name: {name}\n"))
    }
    if router {
        contents.push_str("router: true\n");
    }
    if performance {
        contents.push_str("performance: true\n")
    }
    if let Some(t) = https {
        contents.push_str(&format!("https: {t}\n"))
    }
    if !versions.is_empty() {
        contents.push_str(&stack(&versions)?.yaml());
    }
    File::create_new(CONFIG)?.write_all(contents.as_bytes())?;
    if auto_settings
        && root.join(&dir).join("sites/default/settings.php").is_file()
        && let Err(error) = crate::drupal::configure(&root, &dir, stack(&versions)?.engine)
    {
        eprintln!("Drupal settings left for manual setup: {error}");
    }
    println!("Created {CONFIG} for {name} ({}, port {n})", backend.name);
    Ok(())
}

pub fn load(dir: &Path) -> Result<Project> {
    let root = dir
        .ancestors()
        .find(|p| p.join(CONFIG).is_file())
        .ok_or("Run mdev init in the project root first")?;
    if root.parent().is_none()
        || env::home_dir().as_deref() == Some(root)
        || root.to_str().is_none_or(|s| s.contains([':', ',']))
    {
        return Err("Use a dedicated project directory without commas or colons".into());
    }
    let text = fs::read_to_string(root.join(CONFIG))?;
    let fields = fields(&text, false)?;
    let http = port(fields.get("port").ok_or("Missing port")?)?;
    let https = fields.get("https").map(|s| port(s)).transpose()?;
    if https == Some(http) {
        return Err("Choose different HTTP and HTTPS ports".into());
    }
    let router = fields.get("router").unwrap_or(&"false").parse()?;
    if router && https.is_none() {
        return Err(
            "Router needs an HTTPS backend. Use mdev init --router for a new project.".into(),
        );
    }
    Ok(Project {
        router,
        stack: stack(&fields)?,
        root: root.to_owned(),
        docroot: docroot(root, fields.get("docroot").unwrap_or(&"web"))?,
        port: http,
        https,
        name: fields
            .get("name")
            .map(|s| slug(s))
            .unwrap_or_else(|| default_name(root)),
        server: server(fields.get("server").unwrap_or(&"apache"))?,
        performance: fields.get("performance").unwrap_or(&"false").parse()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stack::{DEFAULT, Engine};

    #[test]
    fn parses_nested_versions_and_defaults() {
        let old = fields("port: 8090\nserver: nginx", false).unwrap();
        assert_eq!(stack(&old).unwrap(), DEFAULT);
        let config = "php_version: '8.5'\ndatabase:\n  type: mariadb\n  version: \"12.3\" # test\nhooks:\n  post-start:\n    - exec: true";
        let s = stack(&fields(config, true).unwrap()).unwrap();
        assert_eq!(s.key(), "php8.5-mariadb12.3");
        assert_eq!(stack(&fields(&s.yaml(), false).unwrap()).unwrap(), s);
        assert_eq!(
            stack(&fields("database:\n  type: postgres", false).unwrap())
                .unwrap()
                .engine,
            Engine::Postgres
        );
        for config in [
            "database: mysql",
            "type: mariadb",
            "database:\n  version: 11.4",
            "database:\n  type: mysql\n  type: sqlite",
            "database:\n  type: mysql\n  version: 11.4",
            "php_version: 8.4;echo bad",
            "php_version: 8.6",
        ] {
            assert!(
                fields(config, false).and_then(|v| stack(&v)).is_err(),
                "{config}"
            );
        }
    }
}
