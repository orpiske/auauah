//! `amaru-bot`, the command that runs the bots' containers, on this machine
//! or on a host that SSH reaches.

use crate::{
    settings::{HostSettings, Settings},
    tunnel::Tunnels,
};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{net::IpAddr, process::Stdio, time::Duration};
use tokio::{process::Command, sync::Mutex};

/// Listing asks the container runtime a few questions for each bot.
const TIMEOUT: Duration = Duration::from_secs(60);
/// A start may have to download the bot's image first.
const START_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// A bot has 30 seconds to end its work.
const STOP_TIMEOUT: Duration = Duration::from_secs(120);
/// How much of what a failed command says is shown: the reason comes last,
/// after the progress of a download.
const LAST_LINES: usize = 4;
/// A command over SSH gets a shorter `PATH` than a terminal: these are the
/// folders where `amaru-bot` and the container runtimes usually are.
const FOLDERS: &str = "$HOME/.local/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin";

/// A bot as `amaru-bot list --json` prints it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    /// The container's state, or `stopped` without one.
    pub state: String,
    pub url: Option<String>,
    pub image: Option<String>,
    /// Why Auauah cannot reach the bot, though it may run.
    #[serde(skip)]
    pub problem: Option<String>,
}

/// A machine with bots, and its `amaru-bot`.
#[derive(Debug)]
pub struct Machine {
    /// `None` is this machine.
    pub host: Option<HostSettings>,
    command: String,
    ssh: String,
    /// One SSH connection at a time: a server drops some of many new ones.
    turn: Mutex<()>,
    /// One start at a time. It has a connection of its own: the bots that
    /// run are not to wait for it.
    start_turn: Mutex<()>,
    tunnels: Tunnels,
}

impl Machine {
    /// This machine, unless the settings leave it out, and the hosts.
    pub fn all(settings: &Settings) -> Vec<Self> {
        let machine = |command: &String, host| Self {
            host,
            command: command.clone(),
            ssh: settings.ssh_command.clone(),
            turn: Mutex::new(()),
            start_turn: Mutex::new(()),
            tunnels: Tunnels::default(),
        };
        let here = Some(&settings.amaru_bot).filter(|c| !c.is_empty());
        let here = here.map(|command| machine(command, None));
        let hosts = settings.hosts.iter();
        let hosts = hosts.map(|h| machine(&h.amaru_bot, Some(h.clone())));
        here.into_iter().chain(hosts).collect()
    }

    /// The host's name; `None` on this machine.
    pub fn name(&self) -> Option<&str> {
        self.host.as_ref().map(|h| h.name.as_str())
    }

    pub async fn list(&self) -> Result<Vec<Row>> {
        let out = self
            .run(&["list", "--json"])
            .await
            .context("cannot list the bots (amaru-bot must know `list --json`)")?;
        let mut rows: Vec<Row> = serde_json::from_str(&out)
            .context("cannot read the output of amaru-bot list --json")?;
        let address = match &self.host {
            None => None,
            Some(host) => Some(self.address(host).await?),
        };
        for row in &mut rows {
            match &address {
                // A bot bound to every address is reached on this machine's own.
                None => {
                    let url = row.url.take();
                    row.url = url.map(|u| u.replace("://0.0.0.0:", "://127.0.0.1:"));
                }
                Some(address) => place(row, address),
            }
        }
        let urls: Vec<&str> = rows.iter().filter_map(|r| r.url.as_deref()).collect();
        self.tunnels.keep(&urls);
        Ok(rows)
    }

    /// The address on this machine that leads to the bot at `url` through
    /// SSH, when there is such a way.
    pub fn tunnel(&self, url: &str) -> Option<String> {
        self.tunnels.to(url)
    }

    /// Open a way through SSH to the bot at `url`. `None` on this machine, or
    /// when it does not work.
    pub async fn open_tunnel(&self, url: &str) -> Option<String> {
        let host = self.host.as_ref()?;
        let _turn = self.turn.lock().await;
        self.tunnels.open(url, self.ssh(), host.target()).await
    }

    /// The way to `url` leads nowhere.
    pub fn close_tunnel(&self, url: &str) {
        self.tunnels.failed(url);
    }

    /// `ssh` with the options that every use needs.
    fn ssh(&self) -> Command {
        let mut ssh = Command::new(&self.ssh);
        // Never ask for a password: nobody is there to type it.
        ssh.args(["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10"])
            .args(["-o", "LogLevel=ERROR"]);
        ssh
    }

    /// The token the bot's API asks for.
    pub async fn token(&self, bot: &str) -> Result<String> {
        self.run(&["token", bot]).await
    }

    /// Start the bot, or restart it when it runs, and wait until it runs.
    /// `pull` gets the newest image first; without it, only a missing image is
    /// downloaded. Without `image`, the config file of `amaru-bot` names it.
    pub async fn start(
        &self,
        bot: &str,
        restart: bool,
        image: Option<&str>,
        pull: bool,
    ) -> Result<()> {
        let _turn = self.start_turn.lock().await;
        let mut args = vec![if restart { "restart" } else { "run" }, bot];
        args.extend(image.iter().flat_map(|image| ["--image", *image]));
        args.extend(pull.then_some("--pull"));
        self.command(&args, START_TIMEOUT).await?;
        Ok(())
    }

    /// Stop the bot, also while another one starts.
    pub async fn stop(&self, bot: &str) -> Result<()> {
        self.command(&["stop", bot], STOP_TIMEOUT).await?;
        Ok(())
    }

    async fn run(&self, args: &[&str]) -> Result<String> {
        let _turn = match &self.host {
            Some(_) => Some(self.turn.lock().await),
            None => None,
        };
        self.command(args, TIMEOUT).await
    }

    async fn command(&self, args: &[&str], limit: Duration) -> Result<String> {
        let Some(host) = &self.host else {
            let mut command = Command::new(&self.command);
            return output(command.args(args), &self.command, limit).await;
        };
        let args: Vec<String> = args.iter().map(|a| quoted(a)).collect();
        let script = format!(
            "PATH=\"$PATH:{FOLDERS}\"; export PATH; {} {}",
            self.command,
            args.join(" ")
        );
        let mut ssh = self.ssh();
        ssh.args(["--", host.target()])
            // The person's shell there may not be a POSIX one.
            .arg(format!("sh -c {}", quoted(&script)));
        output(&mut ssh, &format!("ssh {}", host.target()), limit).await
    }

    /// Where the bots of `host` are: the address in the settings, or the one
    /// that SSH connects to, which may come from `~/.ssh/config`.
    async fn address(&self, host: &HostSettings) -> Result<String> {
        if let Some(address) = &host.address {
            return Ok(address.clone());
        }
        let mut ssh = Command::new(&self.ssh);
        let config = output(ssh.args(["-G", "--", host.target()]), "ssh -G", TIMEOUT).await?;
        let found = config.lines().find_map(|l| l.strip_prefix("hostname "));
        found.map(str::to_owned).context("ssh -G names no host")
    }
}

/// Give the bot the URL that reaches it on its host at `address`.
fn place(row: &mut Row, address: &str) {
    let Some(url) = row.url.take() else { return };
    let parts = url.strip_prefix("http://").and_then(|u| u.rsplit_once(':'));
    let Some((bind, port)) = parts else {
        row.url = Some(url);
        return;
    };
    let ip: Option<IpAddr> = bind.trim_matches(['[', ']']).parse().ok();
    if bind == "localhost" || ip.is_some_and(|ip| ip.is_loopback()) {
        row.problem = Some(format!(
            "It accepts connections only from its own machine. Set bind = 0.0.0.0 in \
             ~/.config/amaru-bot/config there, then run amaru-bot restart {}",
            row.name
        ));
    } else if ip.is_some_and(|ip| ip.is_unspecified()) {
        let v6 = address.contains(':') && !address.starts_with('[');
        row.url = Some(if v6 {
            format!("http://[{address}]:{port}")
        } else {
            format!("http://{address}:{port}")
        });
    } else {
        row.url = Some(url);
    }
}

/// `text` as one word of a shell.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// What `command` prints. `name` is what errors call it.
async fn output(command: &mut Command, name: &str, limit: Duration) -> Result<String> {
    let child = command.stdin(Stdio::null()).kill_on_drop(true).output();
    let output = tokio::time::timeout(limit, child)
        .await
        .with_context(|| format!("{name} took more than {} seconds", limit.as_secs()))?
        .with_context(|| format!("cannot run {name}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        bail!("{name}: {}", last_lines(&error));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn last_lines(text: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let skipped = lines.len().saturating_sub(LAST_LINES);
    lines.get(skipped..).unwrap_or_default().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(url: &str, address: &str) -> (Option<String>, bool) {
        let mut row = Row {
            name: "a".into(),
            state: "running".into(),
            url: Some(url.into()),
            image: None,
            problem: None,
        };
        place(&mut row, address);
        (row.url, row.problem.is_some())
    }

    #[test]
    fn a_bot_on_a_host_is_reached_at_the_hosts_address() {
        let at = |url: &str| (Some(url.to_owned()), false);
        assert_eq!(
            placed("http://0.0.0.0:8766", "mini.local"),
            at("http://mini.local:8766")
        );
        assert_eq!(
            placed("http://0.0.0.0:8766", "fd00::2"),
            at("http://[fd00::2]:8766")
        );
        // Bound to one address of the host: that one.
        assert_eq!(
            placed("http://10.0.0.5:8766", "mini.local"),
            at("http://10.0.0.5:8766")
        );
        // A link to 127.0.0.1 would open another machine's bot.
        assert_eq!(placed("http://127.0.0.1:8766", "mini.local"), (None, true));
        assert_eq!(placed("http://localhost:8766", "mini.local"), (None, true));
    }

    #[test]
    fn a_failure_shows_its_end_and_not_the_download() {
        let said = "Trying to pull\nCopying a\nCopying b\n\nError: no space\namaru-bot: failed\n";
        let end = "Copying a\nCopying b\nError: no space\namaru-bot: failed";
        assert_eq!(last_lines(said), end);
        assert_eq!(last_lines(" \n"), "");
    }

    #[test]
    fn a_word_stays_one_word_in_a_shell() {
        assert_eq!(quoted("a; b'c"), r"'a; b'\''c'");
    }
}
