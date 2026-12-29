use super::{Result, project::Project, run};
use std::{env, fs, os::unix::fs::DirBuilderExt, path::PathBuf, process::Command};

pub fn certs(id: &str, p: &Project) -> Result<PathBuf> {
    let dir = env::home_dir()
        .ok_or("Missing home directory")?
        .join("Library/Application Support/mdev/tls")
        .join(id);
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let host = format!("{}.localhost", p.name);
    let cert = dir.join("site.pem");
    let key = dir.join("key.pem");
    if !key.is_file()
        || !cert.is_file()
        || fs::read_to_string(dir.join("host")).ok().as_ref() != Some(&host)
        || !Command::new("/usr/bin/openssl")
            .args(["x509", "-noout", "-checkend", "86400", "-in"])
            .arg(&cert)
            .output()?
            .status
            .success()
    {
        run(Command::new("mkcert")
            .arg("-cert-file")
            .arg(&cert)
            .arg("-key-file")
            .arg(&key)
            .arg(&host))
        .map_err(|e| {
            format!("mkcert failed ({e}). Install mkcert and configure its local CA first.")
        })?;
        fs::write(dir.join("host"), host)?;
    }
    Ok(dir)
}
