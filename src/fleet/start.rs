//! Starting a bot that is stopped, or a new one.

use super::{Bot, Fleet, Found, RUNNING, label};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// A bot that stops sooner than this after its start did not stop by itself.
/// It is also how long a bot that was started may take to answer.
const SETTLING: Duration = Duration::from_secs(120);

/// How long the page shows the token of a bot after such a start by itself.
const FRESH: Duration = Duration::from_secs(60 * 60);
/// The state of a bot that no `amaru-bot` has listed yet.
const NEW: &str = "new";

/// A start that the person asks for.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wanted {
    /// The bot's name on its machine.
    pub name: String,
    /// `None` is Auauah's own machine.
    #[serde(default)]
    pub host: Option<String>,
    /// Get the newest image first.
    #[serde(default)]
    pub pull: bool,
    /// The image, for this start and the later ones. With it, the bot may be
    /// a new one.
    #[serde(default)]
    pub image: Option<String>,
}

impl Wanted {
    /// Nothing here may be taken for an option of `amaru-bot`.
    fn check(&self) -> Result<()> {
        let word = |w: &str| {
            let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
            !w.is_empty() && w.bytes().all(plain)
        };
        if !self.name.split('-').all(word) {
            bail!("A bot's name has lowercase letters, digits and single dashes");
        }
        let Some(image) = &self.image else {
            return Ok(());
        };
        let known = |b: u8| b.is_ascii_alphanumeric() || b"._-/:@".contains(&b);
        if !image.starts_with(|c: char| c.is_ascii_alphanumeric()) || !image.bytes().all(known) {
            bail!(
                "'{image}' is not the name of an image, such as quay.io/you/amaru-light-bot:latest"
            );
        }
        Ok(())
    }
}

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

    /// Whether only the start that the person asked for knows it.
    pub(super) fn is_new(&self) -> bool {
        self.found.state == NEW
    }

    /// Whether it is being started, or was just now.
    pub(super) fn starts(&self) -> bool {
        match &self.start {
            Some(Start::Asked) => true,
            Some(Start::Done(at)) => self.runs() && at.elapsed() < SETTLING,
            _ => false,
        }
    }

    fn check_stopped(&self, label: &str) -> Result<()> {
        if self.runs() {
            bail!("{label} runs already");
        }
        if self.starts() {
            bail!("{label} is being started already");
        }
        Ok(())
    }

    pub(super) fn is_fresh(&self) -> bool {
        self.runs() && self.imaged_at.is_some_and(|at| at.elapsed() < FRESH)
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
    /// Start a bot, and return at once: the view tells how it goes.
    pub fn start(self: &Arc<Self>, mut wanted: Wanted) -> Result<()> {
        wanted.check()?;
        let label = label(&wanted.name, wanted.host.as_deref());
        let machine = {
            let mut state = self.lock();
            let state = &mut *state;
            if wanted.image.is_some() && !state.bots.contains_key(&label) {
                let bot = self.new_bot(&wanted)?;
                state.bots.insert(label.clone(), bot);
            }
            let bot = state.bots.get_mut(&label);
            let Some((bot, machine)) = bot.and_then(|b| b.found.machine.map(|m| (b, m))) else {
                bail!("No amaru-bot that Auauah asks knows {label}");
            };
            bot.check_stopped(&label)?;
            match &wanted.image {
                Some(image) => {
                    state.images.keep(&label, image)?;
                    bot.imaged_at = Some(Instant::now());
                }
                None => wanted.image = state.images.of(&label).map(str::to_owned),
            }
            bot.start = Some(Start::Asked);
            machine
        };
        let fleet = Arc::clone(self);
        tokio::spawn(async move { fleet.run(&label, machine, &wanted).await });
        Ok(())
    }

    /// A bot that its machine does not know yet.
    fn new_bot(&self, wanted: &Wanted) -> Result<Bot> {
        let host = wanted.host.as_deref();
        let machine = self.machines.iter().position(|m| m.name() == host);
        let machine = machine.context("Auauah runs no amaru-bot on that machine")?;
        let found = Found {
            state: NEW.into(),
            url: None,
            image: None,
            machine: Some(machine),
            problem: None,
        };
        Ok(Bot::new(wanted.name.clone(), found, None))
    }

    async fn run(&self, label: &str, index: usize, wanted: &Wanted) {
        let Some(machine) = self.machines.get(index) else {
            return;
        };
        let image = wanted.image.as_deref();
        let start = match machine.start(&wanted.name, image, wanted.pull).await {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_or_an_image_is_never_an_option() {
        let ok = |name: &str, image: Option<&str>| {
            let (name, image) = (name.to_owned(), image.map(str::to_owned));
            let wanted = Wanted {
                name,
                image,
                ..Wanted::default()
            };
            wanted.check().is_ok()
        };
        assert!(ok("midnight-saci", None));
        assert!(ok("a", Some("localhost:5000/me/amaru-light-a@sha256:0f")));
        for name in ["", "-a", "a--b", "--all", "A", "a b"] {
            assert!(!ok(name, None), "{name}");
        }
        for image in ["", "--pull", "a b", "a;b", "a$(b)"] {
            assert!(!ok("a", Some(image)), "{image}");
        }
    }
}
