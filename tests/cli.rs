use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn project_lifecycle() {
    let dir = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("mdev test {}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let fake = dir.join("container");
    fs::write(&fake,r#"#!/bin/sh
set -eu
printf '%s\n' "$@" >> "$BASE/log"
case $1 in
 --version) echo "container test" ;;
 system) test "$2" = status ;;
 build)
   test "$2" = --target && test "$3" = nginx && test "$5" = mdev-drupal:nginx-v3
   for f in Dockerfile boot.sh nginx.conf Caddyfile; do test -s "$6/$f"; done
   test "$(grep -c 'git patch unzip' "$6/Dockerfile")" = 2
   grep -q 'fastcgi_buffer_size 128k;' "$6/nginx.conf"
   test ! -e "$6/log"
   echo "$6" > "$BASE/context"
   ;;
 image) test "$2" = inspect && test ! -f "$BASE/missing" ;;
 list) if test -f "$BASE/running" || { test "$#" = 3 && test -f "$BASE/id"; }; then cat "$BASE/id"; fi ;;
 run) echo "$4" > "$BASE/id"; touch "$BASE/running" ;;
 stop) rm "$BASE/running" ;;
 start) touch "$BASE/running" ;;
 exec) case "$*" in
   *printenv*) echo 9090 ;;
   *MDEV_OPTIONS*) echo false-0 php8.4-mariadb11.8 ;;
   *MDEV_SERVER*) echo apache ;;
   *--binary-mode*) cat > "$BASE/input" ;;
   *fail-test*) exit 9 ;;
 esac ;;
 *) exit 1 ;;
esac
"#).unwrap();
    fs::set_permissions(fake, fs::Permissions::from_mode(0o755)).unwrap();
    let invoke = |args: &[&str], ok: bool| {
        let result = Command::new(env!("CARGO_BIN_EXE_mdev"))
            .current_dir(&dir)
            .env("BASE", &dir)
            .env(
                "MDEV_BENCH_CACHED",
                if dir.join("cached").exists() {
                    "1"
                } else {
                    "0"
                },
            )
            .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(result.status.success(), ok, "{args:?} {result:?}");
        String::from_utf8(result.stdout).unwrap()
    };
    assert!(invoke(&["--version"], true).contains(env!("CARGO_PKG_VERSION")));
    assert!(invoke(&["doctor"], true).contains("container test"));
    invoke(&["build", "invalid"], false);
    invoke(&["build", "nginx"], true);
    let context = fs::read_to_string(dir.join("context")).unwrap();
    assert!(!std::path::Path::new(context.trim()).exists());
    invoke(&["init", "80"], false);
    invoke(&["init", "9090", "unknown"], false);
    invoke(&["init", "9090"], true);
    invoke(&["init"], false);
    assert!(invoke(&["status"], true).contains("not created"));
    invoke(&["start"], true);
    invoke(&["start"], true);
    invoke(&["composer", "require", "foo/bar:^1 || ^2"], true);
    invoke(&["drush", "cr"], true);
    invoke(&["drush", "fail-test"], false);
    fs::write(dir.join("dump.sql"), "SELECT 123;").unwrap();
    invoke(&["import-db", "dump.sql"], true);
    assert_eq!(
        fs::read_to_string(dir.join("input")).unwrap(),
        "SELECT 123;"
    );
    fs::write(dir.join("dump.sql.gz"), [31, 139, 8, 0]).unwrap();
    invoke(&["import-db", "dump.sql.gz"], true);
    assert_eq!(fs::read(dir.join("input")).unwrap(), [31, 139, 8, 0]);
    invoke(&["stop"], true);
    assert!(invoke(&["status"], true).contains("stopped"));
    invoke(&["start"], true);
    fs::write(dir.join(".mdev.yaml"), "port: 9091").unwrap();
    invoke(&["start"], false);
    let log = fs::read_to_string(dir.join("log")).unwrap();
    assert_eq!(log.lines().filter(|l| *l == "run").count(), 1);
    assert!(log.contains(&format!(
        "{}:/app\n--publish\n127.0.0.1:9090:80",
        dir.display()
    )));
    assert!(log.contains("composer\nrequire\nfoo/bar:^1 || ^2\n"));
    assert!(log.contains("vendor/bin/drush\ncr"));
    assert!(log.contains("gzip -dc |"));
    for (name, port) in [("nginx", 80), ("frankenphp", 8080)] {
        for file in ["id", "running", ".mdev.yaml", "log"] {
            fs::remove_file(dir.join(file)).unwrap();
        }
        invoke(&["init", "9090", name], true);
        if name == "nginx" {
            fs::write(dir.join("missing"), "").unwrap();
        }
        // The fake runtime always reports Apache, so the mismatch must be caught.
        invoke(&["start"], false);
        let log = fs::read_to_string(dir.join("log")).unwrap();
        if name == "nginx" {
            assert!(log.contains("build\n--target\nnginx\n-t\nmdev-drupal:nginx-v3"));
            fs::remove_file(dir.join("missing")).unwrap();
        } else {
            assert!(!log.contains("build\n--target"));
        }
        let rev = if name == "nginx" { "v3" } else { "v2" };
        assert!(log.contains(&format!(
            "127.0.0.1:9090:{port}\nmdev-drupal:{name}-{rev}\n"
        )));
    }
    fs::write(dir.join(".mdev.yaml"), "port: 9090").unwrap();
    invoke(&["start"], true);
    for file in ["id", "running", ".mdev.yaml", "log"] {
        fs::remove_file(dir.join(file)).unwrap();
    }
    invoke(&["init", "9090", "nginx"], true);
    fs::write(dir.join("cached"), "").unwrap();
    fs::write(dir.join("missing"), "").unwrap();
    invoke(&["start"], false);
    assert!(!dir.join("id").exists());
    fs::remove_file(dir.join("missing")).unwrap();
    invoke(&["start"], false); // Fake server reports Apache.
    let log = fs::read_to_string(dir.join("log")).unwrap();
    assert!(!log.contains("build\n--target"));
    assert!(log.contains("127.0.0.1:9090:80\nmdev-drupal:nginx\n"));
    for file in ["id", "running", ".mdev.yaml", "log", "cached"] {
        fs::remove_file(dir.join(file)).unwrap();
    }
    invoke(
        &[
            "init",
            "9090",
            "nginx",
            "--docroot",
            "public",
            "--performance",
        ],
        true,
    );
    invoke(&["start"], false); // Fake container still reports the original options.
    let log = fs::read_to_string(dir.join("log")).unwrap();
    for expected in [
        "MDEV_DOCROOT=public",
        "MDEV_OPTIONS=true-0-public",
        "/app/public/core",
        "/app/public/sites/default/files/php",
        "set_docroot /etc/nginx",
    ] {
        assert!(log.contains(expected), "{expected}");
    }
    assert!(dir.join("public/core").is_dir());
    assert!(!dir.join("web").exists());
    fs::remove_dir_all(dir).unwrap();
}
