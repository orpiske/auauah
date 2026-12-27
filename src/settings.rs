//! The settings file, `auauah.yaml`. It is optional: without it Auauah shows
//! the bots `amaru-bot` knows on this machine.

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{collections::HashSet, net::SocketAddr, path::Path, time::Duration};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Address and port of the page.
    pub listen: SocketAddr,
    /// The `amaru-bot` command that finds the bots on this machine; empty to
    /// show only the bots listed below.
    pub amaru_bot: String,
    /// Seconds between two reads of the bots.
    pub poll_seconds: u64,
    /// Bots that `amaru-bot` did not start.
    pub bots: Vec<ListedBot>,
    pub github: GitHubSettings,
}

/// The person's own GitHub.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct GitHubSettings {
    /// Whether the page shows it.
    pub enabled: bool,
    /// The person's token; without it, the one `gh` is signed in with.
    pub token: Option<String>,
    /// Where the API is.
    pub api: String,
}

impl Default for GitHubSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            token: None,
            api: "https://api.github.com".into(),
        }
    }
}

/// A bot named in the settings file.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ListedBot {
    pub name: String,
    /// Where its page is, such as `http://127.0.0.1:8765`.
    pub url: String,
    /// The token its page asks for, if any.
    #[serde(default)]
    pub token: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            listen: SocketAddr::from(([127, 0, 0, 1], 8700)),
            amaru_bot: "amaru-bot".into(),
            poll_seconds: 10,
            bots: Vec::new(),
            github: GitHubSettings::default(),
        }
    }
}

impl Settings {
    /// Read `path`; a missing file is an error only when it was asked for.
    pub fn load(path: &Path, required: bool) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).with_context(|| format!("in {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !required => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    fn parse(text: &str) -> Result<Self> {
        // A file with only comments is an empty document, not a mapping.
        let settings: Option<Self> = serde_yaml::from_str(text)?;
        let settings = settings.unwrap_or_default();
        settings.check()?;
        Ok(settings)
    }

    fn check(&self) -> Result<()> {
        if self.poll_seconds == 0 {
            bail!("poll_seconds must be at least 1");
        }
        let mut names = HashSet::new();
        for bot in &self.bots {
            if !names.insert(&bot.name) {
                bail!("two bots are named {}", bot.name);
            }
            if !bot.url.starts_with("http://") && !bot.url.starts_with("https://") {
                bail!(
                    "the url of {} must start with http:// or https://",
                    bot.name
                );
            }
        }
        Ok(())
    }

    pub const fn poll_interval(&self) -> Duration {
        Duration::from_secs(self.poll_seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_file_loads() {
        let example = Settings::parse(include_str!("../auauah.example.yaml")).unwrap();
        assert_eq!(example, Settings::default());
    }

    #[test]
    fn reads_listed_bots_and_refuses_mistakes() {
        let text = "bots:\n  - {name: a, url: 'http://10.0.0.2:8765', token: t}\n";
        let settings = Settings::parse(text).unwrap();
        assert_eq!(settings.bots.first().unwrap().token.as_deref(), Some("t"));
        for wrong in [
            "listne: 127.0.0.1:1",
            "poll_seconds: 0",
            "bots: [{name: a, url: 'localhost:1'}]",
            "bots: [{name: a, url: 'http://x'}, {name: a, url: 'http://y'}]",
        ] {
            assert!(Settings::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_missing_file_matters_only_when_it_was_asked_for() {
        let missing = Path::new("/nonexistent/auauah.yaml");
        assert_eq!(Settings::load(missing, false).unwrap(), Settings::default());
        assert!(Settings::load(missing, true).is_err());
    }
}
