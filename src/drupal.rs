use crate::{Result, stack::Engine};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

pub fn settings(root: &Path, docroot: &str, engine: Engine) -> Result<()> {
    let dir = root.join(docroot).join("sites/default").canonicalize()?;
    if !dir.starts_with(root) {
        return Err("Drupal settings directory points outside the project".into());
    }
    let main = fs::read_to_string(dir.join("settings.php"))?;
    if !main.lines().any(|l| {
        let line = l.trim_start();
        (line.starts_with("include") || line.starts_with("require"))
            && line.contains("settings.local.php")
    }) {
        return Err(format!(
            "No active settings.local.php include found in {docroot}/sites/default/settings.php"
        )
        .into());
    }
    let path = dir.join("settings.local.php");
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
    file.write_all(php.as_bytes())?;
    println!(
        "Created {}. Keep this file out of version control.",
        path.display()
    );
    Ok(())
}
