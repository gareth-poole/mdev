use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/bash\nset -eu\n{body}")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn migrates_only_verified_exports_into_empty_databases() {
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("mdev-migrate-{}", std::process::id()));
    fs::create_dir_all(root.join(".ddev")).unwrap();
    fs::create_dir(root.join("tmp")).unwrap();
    fs::write(
        root.join(".ddev/config.yaml"),
        "docroot: public\ndatabase:\n  type: mariadb\n  version: '12.3'\n",
    )
    .unwrap();
    let site = root.join("public/sites/default");
    fs::create_dir_all(&site).unwrap();
    let main = site.join("settings.php");
    let local = site.join("settings.local.php");
    let before = "<?php\n// settings.ddev.php\n";
    fs::write(&main, before).unwrap();
    let invoke = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mdev"))
            .current_dir(&root)
            .env("PATH", format!("{}:/usr/bin:/bin", root.display()))
            .env("TMPDIR", root.join("tmp"))
            .args(args)
            .output()
            .unwrap()
    };
    let config = root.join(".mdev.yaml");
    assert!(invoke(&["init", "--no-settings"]).status.success());
    assert!(!local.exists());
    fs::remove_file(&config).unwrap();
    assert!(invoke(&["init"]).status.success());
    assert!(fs::read_to_string(&main).unwrap().starts_with(before));
    assert!(
        fs::read_to_string(&main)
            .unwrap()
            .contains("require __DIR__")
    );
    assert_eq!(
        fs::metadata(&local).unwrap().permissions().mode() & 0o777,
        0o600
    );
    fs::remove_file(&config).unwrap();
    fs::write(&local, "custom").unwrap();
    assert!(invoke(&["init"]).status.success());
    assert_eq!(fs::read_to_string(&local).unwrap(), "custom");
    assert_eq!(
        fs::read_to_string(&main)
            .unwrap()
            .matches("require __DIR__")
            .count(),
        1
    );
    script(
        &root.join("container"),
        r#"
[[ "$1" == exec && "$*" == *php8.4-mariadb12.3* ]]
if [[ "$*" == *information_schema.tables* ]]; then
  if [[ -f imported ]]; then echo 4; else echo 0; fi
else
  [[ "$2" == -i && "$*" == *"gzip -dc"* ]]
  gzip -dc > imported
fi
"#,
    );
    let migrate = || invoke(&["migrate", "ddev"]);
    let ddev = root.join("ddev");
    script(&ddev, "echo partial | gzip; exit 1");
    assert!(!migrate().status.success());
    script(&ddev, "echo broken");
    assert!(!migrate().status.success());
    assert!(!root.join("imported").exists());
    script(
        &ddev,
        r#"
[[ "$*" == "export-db --compression=gzip --skip-hooks" ]]
echo call >> calls
echo 'SELECT 314159;' | gzip
"#,
    );
    let output = migrate();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        fs::read_to_string(root.join("imported")).unwrap(),
        "SELECT 314159;\n"
    );
    assert!(!migrate().status.success());
    assert_eq!(fs::read_to_string(root.join("calls")).unwrap(), "call\n");
    assert_eq!(fs::read_dir(root.join("tmp")).unwrap().count(), 0);
    fs::remove_dir_all(root).unwrap();
}
