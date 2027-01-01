//! Starting, stopping and restarting a bot.

use super::{Bot, Fleet, Found, RUNNING, State, Status, label};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
    Restart,
}

/// The bot that the person clicked a button for, and how to start it.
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

/// How the last action that the person asked for goes.
#[derive(Clone, Debug)]
pub(super) enum Last {
    /// `amaru-bot` has not ended yet.
    Asked(Action),
    /// It started the bot.
    Started(Instant),
    Failed {
        why: String,
        /// Whether the bot ran after it, once that is known.
        ran: Option<bool>,
    },
}

impl Bot {
    pub(super) fn runs(&self) -> bool {
        self.found.state == RUNNING
    }

    /// Whether only the start that the person asked for knows it.
    pub(super) fn is_new(&self) -> bool {
        self.found.state == NEW
    }

    /// What is being done with it now.
    pub(super) const fn acts(&self) -> Option<Status> {
        match self.last_action {
            Some(Last::Asked(Action::Start)) => Some(Status::Starting),
            Some(Last::Asked(Action::Stop)) => Some(Status::Stopping),
            Some(Last::Asked(Action::Restart)) => Some(Status::Restarting),
            _ => None,
        }
    }

    pub(super) fn just_started(&self) -> bool {
        matches!(self.last_action, Some(Last::Started(at)) if at.elapsed() < SETTLING)
    }

    /// Whether `action` makes sense now.
    fn check(&self, action: Action, label: &str) -> Result<()> {
        if self.acts().is_some() {
            bail!("{label} is being started or stopped already");
        }
        match (action, self.runs()) {
            (Action::Start, true) => bail!("{label} runs already"),
            (Action::Stop | Action::Restart, false) => bail!("{label} does not run"),
            _ => Ok(()),
        }
    }

    pub(super) fn is_fresh(&self) -> bool {
        self.runs() && self.imaged_at.is_some_and(|at| at.elapsed() < FRESH)
    }

    /// Why the last action did not work.
    pub(super) fn failure(&self) -> Option<&str> {
        match &self.last_action {
            Some(Last::Failed { why, .. }) => Some(why),
            _ => None,
        }
    }

    /// Compare the last action with what a list made after it says.
    pub(super) fn settle(&mut self, host: Option<&str>) {
        let runs = self.runs();
        match &mut self.last_action {
            Some(Last::Failed { ran, .. }) => {
                // It was started or stopped since, in another way.
                if *ran.get_or_insert(runs) != runs {
                    self.last_action = None;
                }
            }
            Some(Last::Started(at)) if !runs => {
                let soon = at.elapsed() < SETTLING;
                self.last_action = soon.then(|| Last::Failed {
                    why: stopped_again(&self.name, host),
                    ran: Some(false),
                });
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
    /// Start, stop or restart a bot, and return at once: the view tells how
    /// it goes.
    pub fn act(self: &Arc<Self>, action: Action, mut wanted: Wanted) -> Result<()> {
        wanted.check()?;
        let label = label(&wanted.name, wanted.host.as_deref());
        let machine = self.ask_for(&mut self.lock(), action, &mut wanted, &label)?;
        let fleet = Arc::clone(self);
        tokio::spawn(async move { fleet.run(action, &label, machine, &wanted).await });
        Ok(())
    }

    /// Note what the person asks for, and complete it with the image to use.
    /// Returns the machine of the bot.
    fn ask_for(
        &self,
        state: &mut State,
        action: Action,
        wanted: &mut Wanted,
        label: &str,
    ) -> Result<usize> {
        if wanted.image.is_some() && action != Action::Start {
            bail!("Only a start takes an image");
        }
        if wanted.image.is_some() && !state.bots.contains_key(label) {
            let bot = self.new_bot(wanted)?;
            state.bots.insert(label.to_owned(), bot);
        }
        let bot = state.bots.get_mut(label);
        let Some((bot, machine)) = bot.and_then(|b| b.found.machine.map(|m| (b, m))) else {
            bail!("No amaru-bot that Auauah asks knows {label}");
        };
        bot.check(action, label)?;
        if let Some(image) = &wanted.image {
            state.images.keep(label, image)?;
            bot.imaged_at = Some(Instant::now());
        } else {
            // A restart keeps the image that the bot runs, which its config
            // may not name.
            let image = bot.found.image.as_deref();
            let runs = image.filter(|_| action == Action::Restart);
            let kept = runs.or_else(|| state.images.of(label));
            wanted.image = kept.map(str::to_owned);
        }
        bot.last_action = Some(Last::Asked(action));
        Ok(machine)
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

    async fn run(&self, action: Action, label: &str, index: usize, wanted: &Wanted) {
        let Some(machine) = self.machines.get(index) else {
            return;
        };
        let Wanted {
            name, image, pull, ..
        } = wanted;
        let restart = action == Action::Restart;
        let done = match action {
            Action::Stop => machine.stop(name).await,
            _ => machine.start(name, restart, image.as_deref(), *pull).await,
        };
        let last = match done {
            Ok(()) if action == Action::Stop => None,
            Ok(()) => Some(Last::Started(Instant::now())),
            Err(e) => Some(Last::Failed {
                why: format!("{e:#}"),
                ran: None,
            }),
        };
        // A list that was asked for before now does not know of the action:
        // `look` drops it once this newer one is in.
        self.look(index, |bots| {
            if let Some(bot) = bots.get_mut(label) {
                bot.last_action = last;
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
