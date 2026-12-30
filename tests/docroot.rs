use std::{fs, process::Command};

#[test]
fn server_roots_survive_restarts() {
    let dir = std::env::temp_dir().join(format!("mdev-roots-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let files = [
        (
            "apache",
            "apache2/sites-available/000-default.conf",
            "DocumentRoot /app/web\n",
        ),
        ("apache", "apache2/apache2.conf", "<Directory /app/web>\n"),
        (
            "nginx",
            "nginx/sites-available/default",
            include_str!("../runtime/nginx.conf"),
        ),
        (
            "frankenphp",
            "caddy/Caddyfile",
            include_str!("../runtime/Caddyfile"),
        ),
    ];
    // macOS sed needs a separate backup extension for in-place edits.
    let script = include_str!("../runtime/docroot.sh")
        .replace("/etc/", "./")
        .replace("sed -Ei ", "sed -E -i.bak ");
    for root in ["public", "webroot"] {
        for (_, file, content) in files {
            let path = dir.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        for server in ["nginx", "apache", "frankenphp"] {
            for _ in 0..2 {
                assert!(
                    Command::new("bash")
                        .args(["-c", &script])
                        .env("MDEV_DOCROOT", root)
                        .env("MDEV_SERVER", server)
                        .current_dir(&dir)
                        .status()
                        .unwrap()
                        .success()
                );
            }
        }
        for (_, file, content) in files {
            assert_eq!(
                fs::read_to_string(dir.join(file)).unwrap(),
                content.replace("/app/web", &format!("/app/{root}"))
            );
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
