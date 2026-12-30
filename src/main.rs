mod drupal;
mod https;
mod migrate;
mod performance;
mod project;
mod router;
mod runtime;
mod stack;
use stack::{DEFAULT, Stack};
use std::{
    env,
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    process::{Command, ExitCode, Stdio},
    thread,
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const CONFIG: &str = ".mdev.yaml";
#[derive(Clone, Copy)]
struct Server {
    name: &'static str,
    image: &'static str,
    port: u16,
}

fn server(name: &str) -> Result<Server> {
    match name {
        "apache" => Ok(Server {
            name: "apache",
            image: "mdev-drupal:apache-v2",
            port: 80,
        }),
        "nginx" => Ok(Server {
            name: "nginx",
            image: "mdev-drupal:nginx-v3",
            port: 80,
        }),
        "frankenphp" => Ok(Server {
            name: "frankenphp",
            image: "mdev-drupal:frankenphp-v2",
            port: 8080,
        }),
        _ => Err("Expected apache, nginx or frankenphp".into()),
    }
}

const HELP: &str = "mdev • Drupal 11 on Apple Container
  --version            Print the installed version
  doctor               Check Apple Container and its service
  build [server]       Build project image (default apache outside a project)
  init [port] [server] Set port and apache (default), nginx or frankenphp
  --router             With init, allocate ports and share the native HTTPS router
  router               List registered HTTPS routes
  router plist         Print optional macOS loopback port 443 service definition
  --docroot DIR        With init, set the Drupal document root (default web)
  --php VERSION        Select PHP on init (8.3, 8.4, 8.5)
  --database TYPE:VER  Select MariaDB, MySQL, PostgreSQL or SQLite on init
  --no-settings        Skip Drupal settings integration during init
  --performance        With init, mirror dependencies onto Linux storage
  --https PORT         With init, enable HTTPS via mkcert
  drupal-settings      Create local database settings for an existing Drupal project
  sync                 Refresh guest dependencies after manual edits
  start | stop         Start or stop this project
  status               Show container ID and state
  shell                Open Bash
  composer [args...]   Run Composer
  drush [args...]      Run project Drush
  migrate ddev         Copy DDEV into an empty running mdev MySQL/MariaDB database
  import-db FILE       Load .sql or .sql.gz into db (can overwrite data)
  export-db FILE       Write a new .sql or .sql.gz dump";

fn container(args: &[&str]) -> Command {
    let mut cmd = Command::new("container");
    cmd.args(args);
    cmd
}

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd.status()?;
    if !status.success() {
        return Err(format!("{} failed ({status})", cmd.get_program().to_string_lossy()).into());
    }
    Ok(())
}

fn listed(id: &str, all: bool) -> Result<bool> {
    let mut cmd = container(&["list", "--quiet"]);
    if all {
        cmd.arg("--all");
    }
    let out = cmd.stderr(Stdio::inherit()).output().map_err(|e| {
        format!(
            "Cannot run Apple container CLI ({e}). Install it and run 'container system start'."
        )
    })?;
    if !out.status.success() {
        return Err("container list failed. Check 'container system status'.".into());
    }
    Ok(std::str::from_utf8(&out.stdout)?
        .lines()
        .any(|line| line.trim() == id))
}

fn port(s: &str) -> Result<u16> {
    let n = s
        .trim()
        .parse::<u16>()
        .map_err(|_| "Expected port 1024–65535")?;
    if n < 1024 {
        return Err("Expected port 1024–65535".into());
    }
    Ok(n)
}

fn start(id: &str, p: &project::Project) -> Result<()> {
    let backend = p.server;
    let port = p.port;
    let root = &p.root;
    let options = format!("{}-{}", p.performance, p.https.unwrap_or_default());
    let options = if p.docroot == "web" {
        options
    } else {
        format!("{options}-{}", p.docroot)
    };
    let certs = p.https.map(|_| https::certs(id, p)).transpose()?;
    if !listed(id, false)? {
        if listed(id, true)? {
            run(&mut container(&["start", id]))?;
        } else {
            let image = runtime::ensure(backend, p.stack)?;
            let mut cmd = container(&[
                "run",
                "--detach",
                "--name",
                id,
                "--memory",
                "2G",
                "--env",
                &format!("MDEV_PORT={port}"),
                "--env",
                &format!("MDEV_OPTIONS={options}"),
                "--env",
                &format!("MDEV_DOCROOT={}", p.docroot),
                "--volume",
                &format!("{}:/app", root.display()),
                "--publish",
                &format!("127.0.0.1:{port}:{}", backend.port),
            ]);
            if p.performance {
                performance::mounts(&mut cmd, root, &p.docroot)?;
            }
            if let (Some(t), Some(dir)) = (p.https, certs) {
                cmd.args([
                    "--publish",
                    &format!("127.0.0.1:{t}:8443"),
                    "--volume",
                    &format!("{}:/mdev-tls:ro", dir.display()),
                ]);
            }
            cmd.arg(image);
            if p.docroot != "web" || p.https.is_some() {
                let mut script = String::new();
                if p.docroot != "web" {
                    script.push_str(include_str!("../runtime/docroot.sh"));
                }
                if p.https.is_some() {
                    script.push_str(include_str!("../runtime/https.sh"));
                } else {
                    script.push_str("exec /bin/bash /usr/local/bin/mdev-boot");
                }
                cmd.args(["bash", "-c", &script]);
            }
            run(&mut cmd)?;
        }
    }
    let opts = container(&[
        "exec",
        id,
        "sh",
        "-c",
        r#"echo "${MDEV_OPTIONS:-false-0} ${MDEV_STACK:-php8.4-mariadb11.8}""#,
    ])
    .output()?;
    let actual_options = String::from_utf8(opts.stdout)?;
    if !opts.status.success() || actual_options.trim() != format!("{options} {}", p.stack.key()) {
        return Err(format!("Container {id} has '{}', requested '{options} {}'. Restore the original settings or use a separate checkout. No database migration was attempted.",actual_options.trim(),p.stack.key()).into());
    }
    let actual = container(&["exec", id, "printenv", "MDEV_PORT"]).output()?;
    if !actual.status.success() || String::from_utf8(actual.stdout)?.trim() != port.to_string() {
        return Err(format!("Cannot verify port for {id}. Restore the original .mdev.yaml and check container logs {id}.").into());
    }
    // Older Apache images predate MDEV_SERVER.
    let actual =
        container(&["exec", id, "sh", "-c", "echo \"${MDEV_SERVER:-apache}\""]).output()?;
    if !actual.status.success() || String::from_utf8(actual.stdout)?.trim() != backend.name {
        return Err(format!(
            "Server mismatch for {id}. Restore the original server or create a separate project."
        )
        .into());
    }
    let probe = format!(
        "{} >/dev/null && echo > /dev/tcp/127.0.0.1/{}",
        p.stack.engine.probe(),
        backend.port
    );
    for _ in 0..60 {
        if container(&["exec", id, "bash", "-c", &probe])
            .stderr(Stdio::null())
            .status()?
            .success()
        {
            if p.performance {
                performance::setup(id)?;
            }
            let mut public_port = p.https;
            if p.router {
                let port = router::register(id, p)?;
                public_port = Some(port);
                println!("{}", router::url(&format!("{}.localhost", p.name), port));
            } else if let Some(t) = p.https {
                println!("https://{}.localhost:{t}", p.name);
            }
            println!("{id} services running at http://127.0.0.1:{port}");
            drupal::check(p, id, public_port);
            return Ok(());
        }
        thread::sleep(Duration::from_secs(1));
    }
    Err(format!("Startup timed out. Check container logs {id}").into())
}

fn transfer(id: &str, path: &str, stack: Stack, export: bool) -> Result<()> {
    let gzip = path.ends_with(".sql.gz");
    if !gzip && !path.ends_with(".sql") {
        return Err("Expected FILE.sql or FILE.sql.gz".into());
    }
    let client = stack.engine.client(export);
    let pipeline = match (export, gzip) {
        (true, true) => format!("{client} | gzip -c"),
        (false, true) => format!("gzip -dc | {client}"),
        _ => client.to_owned(),
    };
    let script = format!(
        r#"if [[ ${{MDEV_STACK:-php8.4-mariadb11.8}} != {} ]]; then echo 'Database configuration does not match this container' >&2; exit 1; fi
{pipeline}"#,
        stack.key()
    );
    let mut cmd = container(&["exec"]);
    if !export {
        cmd.arg("-i");
    }
    cmd.args(["--user", "dev", id, "bash", "-o", "pipefail", "-c", &script]);
    if export {
        use std::os::unix::fs::OpenOptionsExt;
        let file = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        if let Err(e) = run(cmd.stdout(file)) {
            let _ = std::fs::remove_file(path);
            return Err(e);
        }
        Ok(())
    } else {
        run(cmd.stdin(File::open(path)?))
    }
}

fn cli() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let action = args.first().map(String::as_str).unwrap_or("help");
    let rest = args.get(1..).unwrap_or_default();
    match action {
        "help" | "-h" | "--help" => {
            println!("{HELP}");
            return Ok(());
        }
        "--version" | "-V" => {
            println!("mdev {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        "__router" if rest.is_empty() => return router::serve(false),
        "__router_socket" if rest.is_empty() => return router::serve(true),
        "router" if rest == ["plist"] => return router::plist(),
        "router" if rest.is_empty() => return router::status(),
        "doctor" if rest.is_empty() => return runtime::doctor(),
        "build" if rest.len() <= 1 => {
            let cwd = env::current_dir()?;
            let (backend, stack) = if cwd.ancestors().any(|p| p.join(CONFIG).is_file()) {
                let p = project::load(&cwd)?;
                (p.server, p.stack)
            } else {
                (server("apache")?, DEFAULT)
            };
            let backend = match rest.first() {
                Some(s) => server(s)?,
                None => backend,
            };
            return runtime::build(backend, stack);
        }
        "init" => return project::init(rest),
        "drupal-settings" | "sync" | "start" | "stop" | "status" | "shell" if rest.is_empty() => (),
        "composer" | "drush" => (),
        "migrate" if rest == ["ddev"] => (),
        "import-db" | "export-db" if rest.len() == 1 => (),
        _ => return Err(HELP.into()),
    }
    let p = project::load(&env::current_dir()?)?;
    let root = &p.root;
    let mut hash = DefaultHasher::new();
    root.hash(&mut hash);
    let id = format!("mdev-{:016x}", hash.finish());
    match action {
        "drupal-settings" => drupal::settings(root, &p.docroot, p.stack.engine),
        "start" => start(&id, &p),
        "migrate" => migrate::ddev(&id, &p),
        "sync" if p.performance => performance::sync(&id, true),
        "sync" => Err("This project already shares the full checkout.".into()),
        "stop" => {
            run(&mut container(&["stop", &id]))?;
            router::remove(&id)
        }
        "status" => {
            let state = if listed(&id, false)? {
                "running"
            } else if listed(&id, true)? {
                "stopped"
            } else {
                "not created"
            };
            println!("{id} {state} (configured {})", p.stack.key());
            Ok(())
        }
        "import-db" | "export-db" => transfer(&id, &rest[0], p.stack, action == "export-db"),
        _ => {
            let composer = p.performance && action == "composer";
            if p.performance && action == "drush" {
                performance::sync(&id, false)?;
            }
            let mut cmd = container(&[
                "exec",
                "--user",
                "dev",
                "--workdir",
                if composer { "/host" } else { "/app" },
                "--env",
                "HOME=/home/dev",
            ]);
            if action == "shell" {
                cmd.args(["-i", "-t"]);
            }
            let bin = match action {
                "shell" => "bash",
                "drush" => "vendor/bin/drush",
                _ => "composer",
            };
            run(cmd.arg(&id).arg(bin).args(rest))?;
            if composer {
                performance::sync(&id, true)?;
            }
            Ok(())
        }
    }
}

fn main() -> ExitCode {
    match cli() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mdev: {e}");
            ExitCode::FAILURE
        }
    }
}
