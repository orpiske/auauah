//! Starting a bot that is stopped.

use super::{Bot, Fleet, RUNNING, label};
use anyhow::{Result, bail};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// A bot that stops sooner than this after its start did not stop by itself.
/// It is also how long a bot that was started may take to answer.
const SETTLING: Duration = Duration::from_secs(120);

/// How the last start that the person asked for goes.
#[derive(Clone, Debug)]
pub(super) enum Start {
    /// `amaru-bot run` has not ended yet.
    Asked,
    /// It said that the bot runs.
    Done(Instant),
    Failed(String),
}

impl Bot {
    pub(super) fn runs(&self) -> bool {
        self.found.state == RUNNING
    }

    /// Whether it is being started, or was just now.
    pub(super) fn starts(&self) -> bool {
        match &self.start {
            Some(Start::Asked) => true,
            Some(Start::Done(at)) => self.runs() && at.elapsed() < SETTLING,
            _ => false,
        }
    }

    /// Why it does not run, though the person started it.
    pub(super) fn start_error(&self) -> Option<&str> {
        match &self.start {
            Some(Start::Failed(why)) if !self.runs() => Some(why),
            _ => None,
        }
    }

    /// Compare the start with what a list made after it says.
    pub(super) fn settle(&mut self, host: Option<&str>) {
        match self.start {
            Some(Start::Failed(_)) if self.runs() => self.start = None,
            Some(Start::Done(at)) if !self.runs() => {
                let soon = at.elapsed() < SETTLING;
                self.start = soon.then(|| Start::Failed(stopped_again(&self.name, host)));
            }
            _ => {}
        }
    }
}

fn stopped_again(bot: &str, host: Option<&str>) -> String {
    let why = format!(
        "It started, then stopped again. To see why, run amaru-bot run {bot} and \
         amaru-bot logs {bot} in a terminal"
    );
    match host {
        // The bots of a user may end with the user's last session.
        Some(host) => format!(
            "{why} on {host}. If it runs from there, and {host} uses Podman on Linux, \
             run loginctl enable-linger there once"
        ),
        None => why,
    }
}

impl Fleet {
    /// Start the bot that `host` calls `name`, and return at once: the view
    /// tells how it goes.
    pub fn start(self: &Arc<Self>, name: &str, host: Option<&str>) -> Result<()> {
        let label = label(name, host);
        let machine = {
            let mut state = self.lock();
            let bot = state.bots.get_mut(&label);
            let Some((bot, machine)) = bot.and_then(|b| b.found.machine.map(|m| (b, m))) else {
                bail!("No amaru-bot that Auauah asks knows {label}");
            };
            if bot.runs() {
                bail!("{label} runs already");
            }
            if bot.starts() {
                return Ok(());
            }
            bot.start = Some(Start::Asked);
            machine
        };
        let fleet = Arc::clone(self);
        let name = name.to_owned();
        tokio::spawn(async move { fleet.run(&label, &name, machine).await });
        Ok(())
    }

    async fn run(&self, label: &str, name: &str, index: usize) {
        let Some(machine) = self.machines.get(index) else {
            return;
        };
        let start = match machine.start(name).await {
            Ok(()) => Start::Done(Instant::now()),
            Err(e) => Start::Failed(format!("{e:#}")),
        };
        // A list that was asked for before now does not know of the start:
        // `look` drops it once this newer one is in.
        self.look(index, |bots| {
            if let Some(bot) = bots.get_mut(label) {
                bot.start = Some(start);
            }
        })
        .await;
        self.read(label).await;
    }
}
