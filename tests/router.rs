use std::{fs, os::unix::fs::PermissionsExt, process::Command, time::Duration};

#[test]
fn router_lifecycle() {
    let home = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("mdev-router-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    for (name, body) in [
        ("mkcert", "touch \"$2\" \"$4\""),
        (
            "container",
            r#"
case "$1" in
  run) echo "$4" > id ;;
  list) if test -f id; then cat id; fi ;;
  stop) rm id ;;
  exec) case "$*" in
    *MDEV_OPTIONS*) echo "false-$(awk '/^https:/{print $2}' .mdev.yaml) php8.4-mariadb11.8" ;;
    *MDEV_PORT*) awk '/^port:/{print $2}' .mdev.yaml ;;
    *MDEV_SERVER*) echo nginx ;;
  esac ;;
esac"#,
        ),
    ] {
        let file = home.join(name);
        fs::write(&file, format!("#!/bin/bash\nset -eu\n{body}\n")).unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let invoke = |site: &str, args: &[&str], success: bool| {
        let path = home.join(site);
        fs::create_dir_all(&path).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_mdev"))
            .args(args)
            .current_dir(path)
            .env("HOME", &home)
            .env("PATH", format!("{}:/bin:/usr/bin", home.display()))
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    for name in ["one", "two", "duplicate"] {
        invoke(name, &["init", "nginx", "--router"], true);
        let file = home.join(name).join(".mdev.yaml");
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("router: true"));
        assert!(text.contains("https: "));
        if name == "duplicate" {
            fs::write(file, text.replace("name: duplicate", "name: one")).unwrap();
        }
        invoke(name, &["start"], name != "duplicate");
    }
    let status = invoke("one", &["router"], true);
    assert!(status.contains("one.localhost") && status.contains("two.localhost"));
    invoke("one", &["stop"], true);
    assert!(!invoke("two", &["router"], true).contains("one.localhost"));
    invoke("two", &["stop"], true);
    for _ in 0..30 {
        if invoke("two", &["router"], true).contains("stopped") {
            fs::remove_dir_all(home).unwrap();
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("router still running")
}
