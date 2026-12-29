use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn sqlite_streams_and_engine_mismatch() {
    let dir = std::env::temp_dir().join(format!("mdev-sql-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let fake = dir.join("container");
    // Exercise the exact transfer pipeline with the Mac's SQLite binary,
    // substituting only the guest file path and environment.
    fs::write(
        &fake,
        r#"#!/bin/bash
set -eu
test "$1" = exec
while [[ $1 != -c ]]; do shift; done
export MDEV_STACK=php8.4-sqlite3
exec bash -o pipefail -c "${2//\/home\/dev\/db.sqlite/db.sqlite}"
"#,
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let invoke = |args: &[&str], ok: bool| {
        let result = Command::new(env!("CARGO_BIN_EXE_mdev"))
            .current_dir(&dir)
            .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(result.status.success(), ok, "{args:?} {result:?}");
    };
    invoke(&["init", "--database", "sqlite:3"], true);
    fs::write(
        dir.join("seed.sql"),
        "CREATE TABLE test(n INTEGER); INSERT INTO test VALUES(314159);",
    )
    .unwrap();
    invoke(&["import-db", "seed.sql"], true);
    invoke(&["export-db", "backup.sql.gz"], true);
    invoke(&["export-db", "backup.sql.gz"], false);
    fs::remove_file(dir.join("db.sqlite")).unwrap();
    invoke(&["import-db", "backup.sql.gz"], true);
    invoke(&["export-db", "verify.sql"], true);
    assert!(
        fs::read_to_string(dir.join("verify.sql"))
            .unwrap()
            .contains("314159")
    );
    fs::write(
        dir.join(".mdev.yaml"),
        "port: 8080\ndatabase:\n  type: mysql\n  version: 8.4\n",
    )
    .unwrap();
    invoke(&["export-db", "wrong.sql"], false);
    assert!(!dir.join("wrong.sql").exists());
    invoke(&["import-db", "seed.sql"], false);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ddev_versions_are_imported_only_at_init() {
    let dir = std::env::temp_dir().join(format!("mdev-ddev-{}", std::process::id()));
    fs::create_dir_all(dir.join(".ddev")).unwrap();
    let path = dir.join(".ddev/config.yaml");
    fs::write(
        &path,
        "name: test\nphp_version: \"8.5\"\ndatabase:\n  type: mariadb\n  version: \"12.3\"\n",
    )
    .unwrap();
    let invoke = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_mdev"))
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    };
    invoke(&["init"]);
    let config = dir.join(".mdev.yaml");
    let text = fs::read_to_string(&config).unwrap();
    assert!(text.contains("php_version: \"8.5\"") && text.contains("version: \"12.3\""));
    fs::remove_file(&config).unwrap();
    invoke(&["init", "--database", "postgres:16", "--php", "8.3"]);
    let text = fs::read_to_string(&config).unwrap();
    assert!(text.contains("php_version: \"8.3\"") && text.contains("type: postgres"));
    let settings = dir.join("web/sites/default");
    fs::create_dir_all(&settings).unwrap();
    fs::write(
        settings.join("settings.php"),
        "include 'settings.local.php';",
    )
    .unwrap();
    invoke(&["drupal-settings"]);
    let local = fs::read_to_string(settings.join("settings.local.php")).unwrap();
    assert!(local.contains("'pgsql'") && local.contains("'5432'"));
    fs::remove_dir_all(dir).unwrap();
}
