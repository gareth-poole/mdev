// Shared loopback TLS passthrough. No private keys or decrypted requests enter this process.
use crate::{Result, project::Project};
use std::{
    env, fs,
    net::{Ipv4Addr, TcpListener},
    os::unix::{fs::DirBuilderExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use tokio::{io::AsyncReadExt, io::AsyncWriteExt, net::TcpStream, time::timeout};

const PLIST: &str = "/Library/LaunchDaemons/dev.mdev.router.plist";

pub fn plist() -> Result<()> {
    let user = Command::new("/usr/bin/id").arg("-un").output()?;
    let name = std::str::from_utf8(&user.stdout)?.trim();
    if !user.status.success() || name.is_empty() || name == "root" {
        return Err("Generate the plist as your regular account".into());
    }
    let exe = env::current_exe()?;
    let brew = Path::new("/opt/homebrew/bin/mdev");
    let executable = if brew.canonicalize().ok().as_ref() == Some(&exe) {
        brew
    } else {
        exe.as_path()
    };
    let escape = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    print!(
        "{}",
        include_str!("../runtime/router.plist")
            .replace("@USER@", &escape(name))
            .replace(
                "@EXE@",
                &escape(executable.to_str().ok_or("Invalid executable path")?)
            )
            .replace(
                "@HOME@",
                &escape(
                    env::home_dir()
                        .and_then(|p| p.into_os_string().into_string().ok())
                        .as_deref()
                        .ok_or("Missing home")?
                )
            )
    );
    Ok(())
}

const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;
const LIMIT: Duration = Duration::from_secs(5);

fn directory() -> Result<PathBuf> {
    Ok(env::home_dir()
        .ok_or("Missing home directory")?
        .join("Library/Application Support/mdev/router"))
}

fn lock(dir: &Path) -> Result<fs::File> {
    let file = fs::File::create(dir.join("state.lock"))?;
    file.lock()?;
    Ok(file)
}

fn routes(dir: &Path) -> Result<Vec<(String, String, u16)>> {
    let mut routes = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "localhost") {
            continue;
        }
        let text = fs::read_to_string(&path)?;
        let (id, port) = text.split_once(' ').ok_or("Invalid router state")?;
        routes.push((
            path.file_name().unwrap().to_string_lossy().into_owned(),
            id.to_owned(),
            port.parse()?,
        ));
    }
    Ok(routes)
}

fn running(dir: &Path) -> Result<Option<u16>> {
    let Ok(port) = fs::read_to_string(dir.join("port")) else {
        return Ok(None);
    };
    match fs::File::open(dir.join("daemon.lock"))?.try_lock() {
        Ok(()) => Ok(None),
        Err(fs::TryLockError::WouldBlock) => Ok(Some(port.parse()?)),
        Err(e) => Err(e.into()),
    }
}

pub fn status() -> Result<()> {
    let dir = directory()?;
    if let Some(port) = running(&dir)? {
        for (host, id, upstream) in routes(&dir)? {
            println!("{id} {} -> 127.0.0.1:{upstream}", url(&host, port));
        }
    } else {
        println!("Router stopped");
    }
    Ok(())
}

fn forget(dir: &Path, id: &str) -> Result<()> {
    for (host, owner, _) in routes(dir)? {
        if id == owner {
            fs::remove_file(dir.join(host))?;
        }
    }
    Ok(())
}

pub fn remove(id: &str) -> Result<()> {
    let dir = directory()?;
    if dir.is_dir() {
        let _guard = lock(&dir)?;
        forget(&dir, id)?;
        if routes(&dir)?.is_empty() {
            fs::write(dir.join("empty"), "")?;
        }
    }
    Ok(())
}

pub fn register(id: &str, p: &Project) -> Result<u16> {
    let dir = directory()?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let _guard = lock(&dir)?;
    let host = format!("{}.localhost", p.name);
    let upstream = p.https.ok_or("Router needs HTTPS")?;
    let current = running(&dir)?;
    let previous = routes(&dir)?;
    if current.is_some() {
        for (name, owner, _) in &previous {
            if *name == host && owner != id {
                return Err(format!(
                    "{host} is already registered by {owner}. Choose a different name."
                )
                .into());
            }
        }
    }
    for (name, owner, _) in previous {
        if current.is_none() || (owner == id && name != host) {
            fs::remove_file(dir.join(name))?;
        }
    }
    if current == Some(upstream) {
        return Err("HTTPS backend conflicts with router".into());
    }
    fs::write(dir.join("pending"), format!("{id} {upstream}"))?;
    fs::rename(dir.join("pending"), dir.join(&host))?;
    if dir.join("empty").exists() {
        fs::remove_file(dir.join("empty"))?;
    }
    if let Some(port) = current {
        return Ok(port);
    }
    let _ = fs::remove_file(dir.join("port"));
    if Path::new(PLIST).is_file() {
        // launchd starts the unprivileged worker on a loopback connection.
        let _ = std::net::TcpStream::connect((LOCAL, 443));
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(25));
            if let Some(port) = running(&dir)? {
                return Ok(port);
            }
        }
        eprintln!("No response from launchd router. Trying a private listener.");
    }
    let mut child = Command::new(env::current_exe()?)
        .arg("__router")
        .process_group(0)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(fs::File::create(dir.join("router.log"))?))
        .spawn()?;
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(25));
        if let Some(port) = running(&dir)? {
            return Ok(port);
        }
        if child.try_wait()?.is_some() {
            break;
        }
    }
    forget(&dir, id)?;
    Err(format!(
        "Router failed to start. Check {}. Direct HTTPS still works.",
        dir.join("router.log").display()
    )
    .into())
}

pub fn url(host: &str, port: u16) -> String {
    if port == 443 {
        format!("https://{host}")
    } else {
        format!("https://{host}:{port}")
    }
}

// Buffer only the initial handshake. Replay every byte, including any data
// following the ClientHello in the last read, to the existing TLS server.
async fn hello(client: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    let mut acceptor = rustls::server::Acceptor::default();
    let mut bytes = Vec::with_capacity(2048);
    let mut buf = [0; 4096];
    while bytes.len() < 65536 {
        let n = client.read(&mut buf).await.ok()?;
        if n == 0 {
            return None;
        }
        bytes.extend_from_slice(&buf[..n]);
        let mut part = &buf[..n];
        while !part.is_empty() {
            if acceptor.read_tls(&mut part).ok()? == 0 {
                return None;
            }
            if let Some(accepted) = acceptor.accept().ok()? {
                return Some((
                    accepted.client_hello().server_name()?.to_ascii_lowercase(),
                    bytes,
                ));
            }
        }
    }
    None
}

async fn forward(mut client: TcpStream, dir: PathBuf, listener: u16) -> Option<()> {
    let (host, bytes) = timeout(LIMIT, hello(&mut client)).await.ok()??;
    let label = host.strip_suffix(".localhost")?;
    if label.is_empty()
        || !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    let state = fs::read_to_string(dir.join(host)).ok()?;
    let port = state.split_once(' ')?.1.parse::<u16>().ok()?;
    if port < 1024 || port == listener {
        return None;
    }
    let mut upstream = timeout(LIMIT, TcpStream::connect((LOCAL, port)))
        .await
        .ok()?
        .ok()?;
    upstream.set_nodelay(true).ok()?;
    client.set_nodelay(true).ok()?;
    upstream.write_all(&bytes).await.ok()?;
    tokio::io::copy_bidirectional(&mut client, &mut upstream)
        .await
        .ok()?;
    Some(())
}

pub fn serve(activated: bool) -> Result<()> {
    let dir = directory()?;
    if activated && routes(&dir)?.is_empty() {
        fs::write(dir.join("empty"), "")?;
    }
    let daemon = fs::File::create(dir.join("daemon.lock"))?;
    daemon.try_lock()?;
    let tcp = if activated {
        use std::os::fd::AsFd;
        let inherited = TcpListener::from(std::io::stdin().as_fd().try_clone_to_owned()?);
        if inherited.local_addr()?.ip() != LOCAL {
            return Err("Expected a loopback listener".into());
        }
        inherited
    } else {
        TcpListener::bind((LOCAL, 443)).or_else(|_| TcpListener::bind((LOCAL, 9443)))?
    };
    let port = tcp.local_addr()?.port();
    tcp.set_nonblocking(true)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let tcp = tokio::net::TcpListener::from_std(tcp)?;
        let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(512));
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        tick.tick().await;
        fs::write(dir.join("port.tmp"), port.to_string())?;
        fs::rename(dir.join("port.tmp"), dir.join("port"))?;
        loop {
            tokio::select! {
                result = tcp.accept() => {
                    let (client, _) = result?;
                    if let Ok(permit) = slots.clone().try_acquire_owned() {
                        let dir = dir.clone();
                        tokio::spawn(async move {
                            let _permit = permit;
                            forward(client, dir, port).await;
                        });
                    }
                }
                _ = tick.tick() => {
                    if dir.join("empty").exists() {
                        let _guard = lock(&dir)?;
                        if routes(&dir)?.is_empty() {
                            fs::remove_file(dir.join("port"))?;
                            drop(tcp);
                            drop(daemon);
                            return Ok(());
                        }
                    }
                }
            }
        }
    })
}
