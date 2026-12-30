use std::{fs, process::Command};

#[test]
fn discovers_drupal_and_ddev_without_modifying_them() {
    let dir = std::env::temp_dir().join(format!("mdev-config-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::create_dir(dir.join(".ddev")).unwrap();
    let ddev = "name: 'My-Site'\ntype: drupal11\ndocroot: web\nwebserver_type: nginx-fpm\n";
    fs::write(dir.join(".ddev/config.yaml"), ddev).unwrap();
    let manifest = r#"{"require":{"drupal/core-recommended":"^11"},"extra":{"drupal-scaffold":{"locations":{"web-root":"web/"}}}}"#;
    fs::write(dir.join("composer.json"), manifest).unwrap();
    let invoke = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mdev"))
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap()
    };
    let config = dir.join(".mdev.yaml");
    assert!(!invoke(&["init", "--https", "8080"]).status.success());
    assert!(!config.exists());
    let result = invoke(&["init", "--performance", "--https", "8443"]);
    assert!(result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains("Detected Drupal"));
    assert_eq!(
        fs::read_to_string(&config).unwrap(),
        "port: 8080\nserver: nginx\ndocroot: web\nname: my-site\nperformance: true\nhttps: 8443\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join(".ddev/config.yaml")).unwrap(),
        ddev
    );
    assert_eq!(
        fs::read_to_string(dir.join("composer.json")).unwrap(),
        manifest
    );
    fs::remove_file(&config).unwrap();
    fs::remove_file(dir.join(".ddev/config.yaml")).unwrap();
    fs::write(
        dir.join("composer.json"),
        manifest.replace("web/", "public/"),
    )
    .unwrap();
    assert!(invoke(&["init"]).status.success());
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("docroot: public\n")
    );
    fs::remove_file(&config).unwrap();
    fs::write(dir.join(".ddev/config.yaml"), "docroot: html\n").unwrap();
    for (flags, expected) in [
        (vec!["init"], "html"),
        (vec!["init", "--docroot", "./public/"], "public"),
        (vec!["init", "--docroot=www"], "www"),
    ] {
        assert!(invoke(&flags).status.success());
        assert!(
            fs::read_to_string(&config)
                .unwrap()
                .contains(&format!("docroot: {expected}\n"))
        );
        fs::remove_file(&config).unwrap();
    }
    std::os::unix::fs::symlink("..", dir.join("outside")).unwrap();
    for invalid in [
        "",
        ".",
        "..",
        "../public",
        "/tmp",
        "vendor",
        "outside",
        "foo;bar",
        ".git",
    ] {
        assert!(
            !invoke(&["init", "--docroot", invalid]).status.success(),
            "{invalid}"
        );
        assert!(!config.exists());
        fs::write(&config, format!("port: 8080\ndocroot: {invalid}\n")).unwrap();
        assert!(!invoke(&["drupal-settings"]).status.success());
        fs::remove_file(&config).unwrap();
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn local_database_settings_are_opt_in_and_never_overwritten() {
    let root = std::env::temp_dir().join(format!("mdev-drupal-{}", std::process::id()));
    let dir = root.join("public/sites/default");
    fs::create_dir_all(&dir).unwrap();
    fs::write(root.join(".mdev.yaml"), "port: 8080\ndocroot: public\n").unwrap();
    let invoke = || {
        Command::new(env!("CARGO_BIN_EXE_mdev"))
            .current_dir(&root)
            .arg("drupal-settings")
            .output()
            .unwrap()
    };
    let main = dir.join("settings.php");
    let local = dir.join("settings.local.php");
    fs::write(&main, "<?php\n// include 'settings.local.php';").unwrap();
    assert!(!invoke().status.success());
    assert!(!local.exists());
    let include = "<?php\n  include $app_root . '/' . $site_path . '/settings.local.php';";
    fs::write(&main, include).unwrap();
    assert!(invoke().status.success());
    let contents = fs::read_to_string(&local).unwrap();
    assert!(contents.contains("$databases['default']['default']"));
    assert!(contents.contains("127.0.0.1"));
    assert!(!contents.contains("@SALT@"));
    assert!(!invoke().status.success());
    assert_eq!(fs::read_to_string(local).unwrap(), contents);
    assert_eq!(fs::read_to_string(main).unwrap(), include);
    fs::remove_dir_all(root).unwrap();
}
