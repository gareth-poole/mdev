use super::{Result, container, run};
use std::{fs, path::Path, process::Command};

pub fn mounts(cmd: &mut Command, root: &Path, docroot: &str) -> Result<()> {
    for dir in [
        "vendor",
        &format!("{docroot}/core"),
        &format!("{docroot}/sites/default/files/php"),
    ] {
        let path = root.join(dir);
        let mut parent = root.to_owned();
        for part in Path::new(dir) {
            parent.push(part);
            if parent.is_symlink() {
                return Err(format!(
                    "Performance mode requires a real directory: {}",
                    parent.display()
                )
                .into());
            }
        }
        fs::create_dir_all(path)?;
        cmd.args(["--volume", &format!("/app/{dir}")]);
    }
    cmd.args(["--volume", &format!("{}:/host", root.display())]);
    Ok(())
}

pub fn sync(id: &str, force: bool) -> Result<()> {
    run(&mut container(&[
        "exec",
        "--user",
        "dev",
        id,
        "bash",
        "-c",
        include_str!("../runtime/sync.sh"),
        "sync",
        if force { "force" } else { "auto" },
    ]))
}

pub fn setup(id: &str) -> Result<()> {
    run(&mut container(&[
        "exec",
        id,
        "bash",
        "-c",
        include_str!("../runtime/performance.sh"),
    ]))?;
    sync(id, false)
}
