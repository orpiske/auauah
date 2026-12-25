//! `amaru-bot`, the command that runs the bots' containers on this machine.

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{process::Stdio, time::Duration};

/// Listing asks the container runtime a few questions for each bot.
const TIMEOUT: Duration = Duration::from_secs(60);

/// A bot as `amaru-bot list --json` prints it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    /// The container's state, or `stopped` without one.
    pub state: String,
    pub url: Option<String>,
    pub image: Option<String>,
}

pub async fn list(command: &str) -> Result<Vec<Row>> {
    let out = run(command, &["list", "--json"])
        .await
        .context("cannot list the bots (amaru-bot must know `list --json`)")?;
    let mut rows: Vec<Row> =
        serde_json::from_str(&out).context("cannot read the output of amaru-bot list --json")?;
    for row in &mut rows {
        // A bot bound to every address is reached on this machine's own.
        row.url = row
            .url
            .take()
            .map(|u| u.replace("://0.0.0.0:", "://127.0.0.1:"));
    }
    Ok(rows)
}

/// The token the bot's API asks for.
pub async fn token(command: &str, bot: &str) -> Result<String> {
    run(command, &["token", bot]).await
}

async fn run(command: &str, args: &[&str]) -> Result<String> {
    let child = tokio::process::Command::new(command)
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(TIMEOUT, child)
        .await
        .with_context(|| format!("{command} took more than {} seconds", TIMEOUT.as_secs()))?
        .with_context(|| format!("cannot run {command}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        bail!("{command} {}: {}", args.join(" "), error.trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
