//! Ways through SSH to bots that cannot be reached over the network.

use anyhow::{Context, Result, bail};
use std::{
    collections::HashMap,
    process::Stdio,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use tokio::{
    net::{TcpListener, TcpStream},
    process::{Child, Command},
};

/// How long SSH may take to connect.
const OPENING: Duration = Duration::from_secs(12);
/// After a way that led nowhere, the wait before the next one.
const PAUSE: Duration = Duration::from_secs(60);

#[derive(Debug)]
enum Way {
    /// `local` is the address on this machine that leads to the bot while
    /// `ssh` runs.
    Open {
        local: String,
        ssh: Box<Child>,
    },
    Failed(Instant),
}

/// The ways to the bots of one host, by the address that did not work.
#[derive(Debug, Default)]
pub struct Tunnels(Mutex<HashMap<String, Way>>);

impl Tunnels {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Way>> {
        // No code panics while it holds the lock halfway through a change.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The address on this machine that leads to the bot at `url`.
    pub fn to(&self, url: &str) -> Option<String> {
        match self.lock().get_mut(url)? {
            Way::Open { local, ssh } => {
                let runs = matches!(ssh.try_wait(), Ok(None));
                runs.then(|| local.clone())
            }
            Way::Failed(_) => None,
        }
    }

    /// Open a way to the bot at `url`. `ssh` has the options and ends before
    /// the host, `target`. `None` when it does not work, or did not a moment
    /// ago.
    pub async fn open(&self, url: &str, ssh: Command, target: &str) -> Option<String> {
        if let Some(Way::Failed(at)) = self.lock().get(url)
            && at.elapsed() < PAUSE
        {
            return None;
        }
        let Ok((local, ssh)) = start(url, ssh, target).await else {
            self.failed(url);
            return None;
        };
        let way = Way::Open {
            local: local.clone(),
            ssh: Box::new(ssh),
        };
        self.lock().insert(url.to_owned(), way);
        Some(local)
    }

    /// The way to `url` leads nowhere: close it.
    pub fn failed(&self, url: &str) {
        let way = Way::Failed(Instant::now());
        self.lock().insert(url.to_owned(), way);
    }

    /// Close the ways to all but the bots at `urls`.
    pub fn keep(&self, urls: &[&str]) {
        self.lock().retain(|url, _| urls.contains(&url.as_str()));
    }
}

async fn start(url: &str, mut ssh: Command, target: &str) -> Result<(String, Child)> {
    let port = url.trim_end_matches('/').rsplit_once(':');
    let port: u16 = port.context("no port")?.1.parse()?;
    // A port that is free now. SSH cannot say which one it took.
    let free = TcpListener::bind("127.0.0.1:0").await?.local_addr()?;
    let mut child = ssh
        // Not through a connection that is shared: it would outlive this one.
        .args(["-o", "ControlPath=none"])
        .args(["-o", "ServerAliveInterval=15"])
        .args(["-L", &format!("{free}:127.0.0.1:{port}")])
        // It ends with its input, and so with Auauah, however that ends.
        .args(["--", target, "cat"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let started = Instant::now();
    while started.elapsed() < OPENING {
        if child.try_wait()?.is_some() {
            bail!("ssh ended");
        }
        // SSH listens once it is connected.
        if TcpStream::connect(free).await.is_ok() {
            return Ok((format!("http://{free}"), child));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    bail!("ssh did not connect in time")
}
