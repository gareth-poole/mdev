use super::{Result, Server, container, run};
use crate::stack::{DEFAULT, Engine, Stack};
use std::{env, fs, os::unix::fs::DirBuilderExt, process};

const FILES: &[(&str, &[u8])] = &[
    ("Dockerfile", include_bytes!("../runtime/Dockerfile")),
    ("boot.sh", include_bytes!("../runtime/boot.sh")),
    ("nginx.conf", include_bytes!("../runtime/nginx.conf")),
    ("Caddyfile", include_bytes!("../runtime/Caddyfile")),
];

pub fn doctor() -> Result<()> {
    println!("mdev {} ({})", env!("CARGO_PKG_VERSION"), env::consts::ARCH);
    run(&mut container(&["--version"])).map_err(
        |_| "Install Apple Container with 'brew install container' or Apple's installer.",
    )?;
    run(&mut container(&["system", "status"]))
        .map_err(|_| "Start Apple Container with 'container system start'.".into())
}

fn variant(stack: Stack, server: Server) -> String {
    let mysql = stack.engine == Engine::MySql;
    let suite = if stack.engine == Engine::Maria && matches!(stack.version, "10.11" | "11.4") {
        "bookworm"
    } else {
        "trixie"
    };
    let base = if server.name == "frankenphp" {
        format!("dunglas/frankenphp:1-php{}-{suite}", stack.php)
    } else {
        format!("debian:{suite}-slim")
    };
    include_str!("../runtime/variant.Dockerfile")
        .replace(
            "@MYSQL_STAGE@",
            if mysql {
                include_str!("../runtime/mysql.stage")
            } else {
                ""
            },
        )
        .replace(
            "@MYSQL_COPY@",
            if mysql {
                "COPY --from=mysqlbin /out/ /"
            } else {
                ""
            },
        )
        .replace("@BASE@", &base)
        .replace("@SERVER@", server.name)
        .replace("@PHP@", stack.php)
        .replace("@ENGINE@", stack.engine.name())
        .replace("@VERSION@", stack.version)
        .replace("@STACK@", &stack.key())
}

pub fn build(server: Server, stack: Stack) -> Result<()> {
    // A private context ensures no application code enters the image build.
    let dir = env::temp_dir().join(format!("mdev-build-{}", process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let result = (|| {
        for (name, content) in FILES {
            fs::write(dir.join(name), content)?;
        }
        let target = if stack == DEFAULT {
            server.name
        } else {
            fs::write(dir.join("Dockerfile"), variant(stack, server))?;
            fs::write(
                dir.join("install.sh"),
                include_bytes!("../runtime/install.sh"),
            )?;
            fs::write(
                dir.join("database.sh"),
                include_bytes!("../runtime/database.sh"),
            )?;
            "selected"
        };
        run(container(&["build", "--target", target, "-t", &stack.image(server)]).arg(&dir))
    })();
    let cleanup = fs::remove_dir_all(dir);
    result?;
    cleanup?;
    Ok(())
}

pub fn ensure(server: Server, stack: Stack) -> Result<String> {
    let cached = server.name == "nginx" && env::var("MDEV_BENCH_CACHED").as_deref() == Ok("1");
    let image = if cached && stack == DEFAULT {
        "mdev-drupal:nginx".to_owned()
    } else {
        stack.image(server)
    };
    if !container(&["image", "inspect", &image])
        .output()?
        .status
        .success()
    {
        if cached {
            return Err(format!("Cached benchmark requires local image {image}").into());
        }
        println!("Building missing {} image…", server.name);
        build(server, stack)?;
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server;
    use std::collections::HashSet;

    #[test]
    fn variants_are_distinct_and_keep_the_existing_default() {
        let mut tags = HashSet::new();
        for backend in ["nginx", "apache", "frankenphp"] {
            let server = server(backend).unwrap();
            assert_eq!(DEFAULT.image(server), server.image);
            for php in ["8.3", "8.4", "8.5"] {
                for db in [
                    "mariadb:10.11",
                    "mariadb:11.4",
                    "mariadb:11.8",
                    "mariadb:12.3",
                    "mysql:8.0",
                    "mysql:8.4",
                    "postgres:16",
                    "postgres:17",
                    "postgres:18",
                    "sqlite:3",
                ] {
                    let (engine, version) = db.split_once(':').unwrap();
                    let s = Stack::parse(Some(php), Some(engine), Some(version)).unwrap();
                    assert!(tags.insert(s.image(server)));
                    if s != DEFAULT {
                        let dockerfile = variant(s, server);
                        assert!(!dockerfile.replace("$@", "").contains('@'));
                        assert!(dockerfile.contains(&format!("MDEV_STACK={}", s.key())));
                        assert_eq!(dockerfile.contains("AS mysqlbin"), engine == "mysql");
                    }
                }
            }
        }
    }
}
