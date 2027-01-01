//! The settings file, `auauah.yaml`. It is optional: without it Auauah shows
//! the bots `amaru-bot` knows on this machine.

use crate::metrics::Hours;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{
    collections::HashSet,
    net::SocketAddr,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Address and port of the page.
    pub listen: SocketAddr,
    /// The `amaru-bot` command that finds the bots on this machine; empty to
    /// show only the bots listed below.
    pub amaru_bot: String,
    /// Other machines whose `amaru-bot` Auauah asks over SSH.
    pub hosts: Vec<HostSettings>,
    /// The `ssh` command. Tests replace it.
    #[serde(skip)]
    pub ssh_command: String,
    /// Seconds between two reads of the bots.
    pub poll_seconds: u64,
    /// Bots that `amaru-bot` did not start.
    pub bots: Vec<ListedBot>,
    pub github: GitHubSettings,
    /// The projects whose issues `auauah triage` looks at.
    pub projects: Vec<ProjectSettings>,
    /// The model that judges the issues; without one only the rules do.
    pub model: Option<ModelSettings>,
    /// The file with the prompt for the model, relative to the settings file;
    /// without it, the built-in one.
    pub prompt: Option<PathBuf>,
    /// Minutes between two looks at the issues for the page; 0 to look only
    /// when asked.
    pub triage_minutes: u64,
    /// Where the suggestions and the metrics are kept: next to the settings file, with the
    /// same name, unless it is set.
    pub database: Option<PathBuf>,
    /// Which pull requests are safe to merge without a closer look.
    pub safe: SafeSettings,
    /// The person's working hours, Monday to Friday, such as `09:00-17:00`:
    /// the metrics then also count the waits in them alone.
    pub working_hours: Option<String>,
}

/// Another machine with bots.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HostSettings {
    /// What the page calls it.
    pub name: String,
    /// What to give `ssh`, such as `me@10.0.0.5` or a host of
    /// `~/.ssh/config`; without it, the name.
    #[serde(default)]
    pub ssh: Option<String>,
    /// Where Auauah and the browser reach its bots; without it, where SSH
    /// connects to.
    #[serde(default)]
    pub address: Option<String>,
    /// The `amaru-bot` command there.
    #[serde(default = "amaru_bot")]
    pub amaru_bot: String,
}

fn amaru_bot() -> String {
    "amaru-bot".into()
}

impl HostSettings {
    /// What to give `ssh`.
    pub fn target(&self) -> &str {
        self.ssh.as_ref().unwrap_or(&self.name)
    }

    fn check(&self) -> Result<()> {
        let word = |w: &str| !w.is_empty() && !w.contains(char::is_whitespace);
        let Self { name, .. } = self;
        if !word(name) {
            bail!("the name of a host is one word, not {name:?}");
        }
        let target = self.target();
        if !word(target) || target.starts_with('-') {
            bail!("the ssh of {name} is user@host or a host, not {target:?}");
        }
        if let Some(address) = &self.address
            && (!word(address) || address.contains('/'))
        {
            bail!("the address of {name} is a host without http:// or a port, not {address:?}");
        }
        if self.amaru_bot.is_empty() {
            bail!("the amaru_bot of {name} is empty");
        }
        Ok(())
    }
}

/// A repository whose issues need suggestions.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProjectSettings {
    /// `owner/name`.
    pub repo: String,
    /// A sentence or two that help the model understand the issues.
    #[serde(default)]
    pub about: Option<String>,
    /// The label that gives an issue to a bot.
    #[serde(default = "implement")]
    pub implement: String,
    /// The label that asks a bot for an analysis.
    #[serde(default = "analyze")]
    pub analyze: String,
    /// Labels of issues to leave alone.
    #[serde(default = "skip")]
    pub skip: Vec<String>,
    /// Days after which a pull request is stale here, in place of the
    /// `stale_days` of `github`.
    #[serde(default)]
    pub stale_days: Option<u32>,
    /// People whose small documentation changes are safe here, besides those
    /// of `safe`.
    #[serde(default)]
    pub people: Vec<String>,
}

fn implement() -> String {
    "needs-implementation".into()
}

fn analyze() -> String {
    "needs-analysis".into()
}

fn skip() -> Vec<String> {
    vec!["epic".into()]
}

impl ProjectSettings {
    /// A project with the default labels.
    pub fn new(repo: &str) -> Self {
        Self {
            repo: repo.into(),
            about: None,
            implement: implement(),
            analyze: analyze(),
            skip: skip(),
            stale_days: None,
            people: Vec::new(),
        }
    }
}

/// A model behind an OpenAI-compatible endpoint.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModelSettings {
    /// The address before `/chat/completions`.
    pub url: String,
    /// The model's name there.
    pub name: String,
    /// The environment variable that holds the key, if the endpoint wants one.
    #[serde(default)]
    pub key_env: Option<String>,
    /// Issues that the page sends to the model in a day at most.
    #[serde(default = "daily_limit")]
    pub daily_limit: u64,
}

const fn daily_limit() -> u64 {
    200
}

impl ModelSettings {
    pub(crate) fn key(&self) -> Result<Option<String>> {
        let Some(name) = &self.key_env else {
            return Ok(None);
        };
        match std::env::var(name) {
            Ok(key) if !key.trim().is_empty() => Ok(Some(key.trim().to_owned())),
            _ => bail!("the model's key is missing: set the environment variable {name}"),
        }
    }
}

/// The person's own GitHub.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct GitHubSettings {
    /// Whether the page shows it.
    pub enabled: bool,
    /// The person's token; without it, the one `gh` is signed in with.
    pub token: Option<String>,
    /// Reads repositories in place of the person, with a limit of its own.
    pub app: Option<AppSettings>,
    /// Where the API is.
    pub api: String,
    /// Days without activity after which a pull request is stale.
    pub stale_days: u32,
}

impl Default for GitHubSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            token: None,
            app: None,
            api: "https://api.github.com".into(),
            stale_days: 14,
        }
    }
}

/// A GitHub App that the person made for Auauah.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AppSettings {
    pub client_id: String,
    /// The file of its private key. A relative one is next to the settings.
    pub key: PathBuf,
}

/// The pull requests that the page offers to merge together.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct SafeSettings {
    /// The logins of the people whose small documentation changes are safe.
    pub people: Vec<String>,
    /// People and organizations whose repositories are all looked at, besides
    /// the person's own ones and the projects.
    pub owners: Vec<String>,
    /// Lines that a small documentation change adds and removes at most.
    pub doc_lines: u64,
}

impl Default for SafeSettings {
    fn default() -> Self {
        Self {
            people: Vec::new(),
            owners: Vec::new(),
            doc_lines: 10,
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
            amaru_bot: amaru_bot(),
            hosts: Vec::new(),
            ssh_command: "ssh".into(),
            poll_seconds: 10,
            bots: Vec::new(),
            github: GitHubSettings::default(),
            projects: Vec::new(),
            model: None,
            prompt: None,
            triage_minutes: 60,
            database: None,
            safe: SafeSettings::default(),
            working_hours: None,
        }
    }
}

impl Settings {
    /// Read `path`; a missing file is an error only when it was asked for.
    pub fn load(path: &Path, required: bool) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let settings = Self::parse(&text);
                let mut settings = settings.with_context(|| format!("in {}", path.display()))?;
                let folder = path.parent().unwrap_or(Path::new(""));
                settings.prompt = settings.prompt.map(|prompt| folder.join(prompt));
                if let Some(app) = &mut settings.github.app {
                    app.key = folder.join(&app.key);
                }
                let database = settings.database.take().map(|file| folder.join(file));
                settings.database = database.or_else(|| Some(path.with_extension("db")));
                Ok(settings)
            }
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
            if !is_http(&bot.url) {
                bail!(
                    "the url of {} must start with http:// or https://",
                    bot.name
                );
            }
        }
        let mut names = HashSet::new();
        for host in &self.hosts {
            host.check()?;
            if !names.insert(&host.name) {
                bail!("two hosts are named {}", host.name);
            }
        }
        self.hours()?;
        for owner in &self.safe.owners {
            let known = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
            if owner.is_empty() || !owner.chars().all(known) {
                bail!("an owner is the name of a person or an organization, not {owner:?}");
            }
        }
        self.check_triage()
    }

    fn check_triage(&self) -> Result<()> {
        let mut repos = HashSet::new();
        for ProjectSettings { repo, .. } in &self.projects {
            check_repo(repo)?;
            if !repos.insert(repo.to_ascii_lowercase()) {
                bail!("the project {repo} is listed twice");
            }
        }
        if let Some(model) = &self.model {
            if !is_http(&model.url) {
                bail!("the url of the model must start with http:// or https://");
            }
            if model.name.is_empty() {
                bail!("the model has no name");
            }
        }
        Ok(())
    }

    /// The project of `repo`: the one listed, or one with the default labels.
    pub fn project(&self, repo: &str) -> Result<ProjectSettings> {
        check_repo(repo)?;
        let mut listed = self.projects.iter();
        let found = listed.find(|p| p.repo.eq_ignore_ascii_case(repo));
        Ok(found.cloned().unwrap_or_else(|| ProjectSettings::new(repo)))
    }

    /// The prompt for the model.
    pub fn prompt_text(&self) -> Result<String> {
        match &self.prompt {
            None => Ok(crate::triage::PROMPT.into()),
            Some(path) => std::fs::read_to_string(path)
                .with_context(|| format!("cannot read the prompt {}", path.display())),
        }
    }

    pub(crate) fn hours(&self) -> Result<Option<Hours>> {
        self.working_hours.as_deref().map(str::parse).transpose()
    }

    pub const fn poll_interval(&self) -> Duration {
        Duration::from_secs(self.poll_seconds)
    }
}

fn is_http(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// The name goes into addresses of GitHub's API.
fn check_repo(repo: &str) -> Result<()> {
    let part = |p: &str| {
        let known = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
        !matches!(p, "" | "." | "..") && p.chars().all(known)
    };
    match repo.split_once('/') {
        Some((owner, name)) if part(owner) && part(name) => Ok(()),
        _ => bail!("a project is owner/name, not {repo:?}"),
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
            "projects: [{repo: amaru-light}]",
            "projects: [{repo: o/a/b}]",
            "projects: [{repo: o/a}, {repo: O/a}]",
            "working_hours: 9 to 5",
            "safe: {owners: [o/a]}",
            "safe: {docs: 10}",
            "model: {url: localhost, name: m}",
            "model: {url: 'http://x', name: ''}",
        ] {
            assert!(Settings::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_host_needs_only_a_name() {
        let text = "hosts: [{name: mini}, {name: big, ssh: me@10.0.0.5, address: big.local}]";
        let hosts = Settings::parse(text).unwrap().hosts;
        let targets: Vec<_> = hosts.iter().map(HostSettings::target).collect();
        assert_eq!(targets, ["mini", "me@10.0.0.5"]);
        assert_eq!(hosts.first().unwrap().amaru_bot, "amaru-bot");
        for wrong in [
            "hosts: [{ssh: me@mini}]",
            "hosts: [{name: mini}, {name: mini, ssh: other}]",
            "hosts: [{name: my mini}]",
            "hosts: [{name: mini, ssh: -oProxyCommand=x}]",
            "hosts: [{name: mini, address: 'http://mini'}]",
            "hosts: [{name: mini, amaru_bot: ''}]",
        ] {
            assert!(Settings::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_project_has_default_labels_and_the_prompt_is_next_to_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auauah.yaml");
        let text = "projects: [{repo: o/a, implement: amaru}]\nprompt: mine.md\n";
        std::fs::write(&path, text).unwrap();
        std::fs::write(dir.path().join("mine.md"), "Mine").unwrap();
        let settings = Settings::load(&path, true).unwrap();
        assert_eq!(settings.prompt_text().unwrap(), "Mine");
        assert_eq!(
            settings.database.as_deref(),
            Some(dir.path().join("auauah.db").as_path())
        );
        let listed = settings.project("O/a").unwrap();
        assert_eq!(
            (listed.implement.as_str(), listed.analyze.as_str()),
            ("amaru", "needs-analysis")
        );
        assert_eq!(
            settings.project("o/b").unwrap(),
            ProjectSettings::new("o/b")
        );
    }

    #[test]
    fn a_missing_file_matters_only_when_it_was_asked_for() {
        let missing = Path::new("/nonexistent/auauah.yaml");
        assert_eq!(Settings::load(missing, false).unwrap(), Settings::default());
        assert!(Settings::load(missing, true).is_err());
    }
}
