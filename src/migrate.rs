use crate::{Result, container, project::Project, run, stack::Engine, transfer};
use std::{env, fs, os::unix::fs::OpenOptionsExt, process::Command};

pub(crate) fn table_count(id: &str, p: &Project) -> Result<u64> {
    let script = format!(
        r#"[[ ${{MDEV_STACK:-php8.4-mariadb11.8}} == {} ]] || exit 1
{} -N -B -e 'SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE()'"#,
        p.stack.key(),
        p.stack.engine.client(false)
    );
    let result = container(&["exec", "--user", "dev", id, "bash", "-c", &script]).output()?;
    if !result.status.success() {
        return Err("Cannot check the destination database. Run mdev start and verify the configured stack.".into());
    }
    Ok(std::str::from_utf8(&result.stdout)?.trim().parse()?)
}

pub fn ddev(id: &str, p: &Project) -> Result<()> {
    if !matches!(p.stack.engine, Engine::Maria | Engine::MySql) {
        return Err("DDEV migration currently supports MariaDB and MySQL only.".into());
    }
    if !p.root.join(".ddev/config.yaml").is_file() {
        return Err("Expected .ddev/config.yaml in this project.".into());
    }
    let config = fs::read_to_string(p.root.join(".ddev/config.yaml"))?;
    if let Some(engine) = crate::project::fields(&config, true)?.get("type")
        && *engine != p.stack.engine.name()
    {
        return Err(
            "DDEV and mdev database types differ. Use matching engines for migration.".into(),
        );
    }
    let empty = || -> Result<()> {
        if table_count(id, p)? != 0 {
            return Err("mdev database already contains tables. Migration cancelled.".into());
        }
        Ok(())
    };
    empty()?;
    // Finish the export before touching the destination. The dump stays outside the checkout.
    let path = env::temp_dir().join(format!("mdev-ddev-{}.sql.gz", std::process::id()));
    let dump = fs::File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)?;
    let result = (|| -> Result<()> {
        println!("Exporting the current DDEV project's db database…");
        run(Command::new("ddev")
            .current_dir(&p.root)
            .args(["export-db", "--compression=gzip", "--skip-hooks"])
            .stdout(dump))
        .map_err(|e| format!("DDEV export failed ({e}). Check ddev start. No import attempted."))?;
        run(Command::new("gzip").arg("-t").arg(&path))?;
        empty()?;
        transfer(
            id,
            path.to_str().ok_or("Invalid temporary path")?,
            p.stack,
            false,
        )?;
        let count = table_count(id, p)?;
        if count == 0 {
            return Err("No tables found after import. Check the DDEV database.".into());
        }
        println!("Imported {count} tables into mdev. Run mdev drush cr to rebuild Drupal caches.");
        Ok(())
    })();
    if let Err(e) = fs::remove_file(&path) {
        eprintln!("Could not remove private dump {}: {e}", path.display());
    }
    result
}
