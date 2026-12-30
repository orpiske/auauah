//! The suggestions as the page shows them, and the loop that keeps them
//! fresh. The model sees an issue again only when it changed, or when the
//! person asks after a change of the prompt or the model.

use super::{
    AT_ONCE, Sorted,
    issues::Issue,
    model::{Confidence, Model, Suggestion},
    sort,
    store::{self, Answer, Judged, Store},
    with_comments,
};
use crate::{
    fleet::Fleet,
    github::GitHub,
    settings::{ProjectSettings, Settings},
};
use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use futures::{StreamExt, stream};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::sync::Notify;

/// The wait after a project could not be read.
const RETRY: Duration = Duration::from_mins(5);
/// Issues that may fail in a row before the round leaves the model alone.
const FAILURES: usize = 3;

/// One project as it was read last.
#[derive(Debug, Default)]
struct Read {
    /// The issues that the rules leave, without their text.
    issues: Vec<Issue>,
    set_aside: BTreeMap<String, usize>,
}

impl Read {
    fn of(sorted: &Sorted) -> Self {
        let mut set_aside = BTreeMap::new();
        for (_, why) in &sorted.set_aside {
            *set_aside.entry(why.rule.clone()).or_default() += 1;
        }
        let rest = sorted.analyzed.iter().chain(&sorted.others);
        Self {
            issues: rest.map(Issue::without_text).collect(),
            set_aside,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Progress {
    done: usize,
    total: usize,
}

#[derive(Debug, Default)]
struct State {
    /// The issues that a round has judged and has to judge.
    running: Option<Progress>,
    /// The next round also judges what another prompt or model judged.
    again: bool,
    read_at: Option<DateTime<Utc>>,
    errors: Vec<String>,
    projects: HashMap<String, Read>,
}

#[derive(Debug)]
pub struct Board {
    settings: Settings,
    fleet: Arc<Fleet>,
    github: GitHub,
    /// Without one, or why it cannot be used, only the rules run.
    model: Result<Option<Model>, String>,
    store: Store,
    wake: Notify,
    state: Mutex<State>,
}

/// An issue with its suggestion.
#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub suggestion: Suggestion,
    pub confidence: Confidence,
    pub reason: String,
    pub missing: Vec<String>,
    /// The person chose this suggestion in place of the model's.
    pub corrected: bool,
}

#[derive(Debug, Serialize)]
pub struct ProjectView {
    pub repo: String,
    /// The labels for the first two suggestions.
    pub implement: String,
    pub analyze: String,
}

#[derive(Debug, Default, Serialize)]
pub struct BoardView {
    pub running: Option<Progress>,
    pub read_at: Option<DateTime<Utc>>,
    pub errors: Vec<String>,
    /// The model's name; `None` when only the rules run.
    pub model: Option<String>,
    pub projects: Vec<ProjectView>,
    pub items: Vec<Item>,
    /// How many issues each rule set aside.
    pub set_aside: BTreeMap<String, usize>,
    /// Issues that the model has not judged.
    pub unjudged: usize,
    /// Issues hidden until they change, as the person asked.
    pub hidden: usize,
    /// Issues judged with another prompt or model.
    pub outdated: usize,
}

impl Board {
    /// `None` when the settings list no projects.
    pub fn new(settings: Settings, fleet: Arc<Fleet>) -> Result<Option<Arc<Self>>> {
        if settings.projects.is_empty() {
            return Ok(None);
        }
        // The page is of use without the model: it says what is wrong.
        let model = Model::from(&settings).map_err(|e| format!("{e:#}"));
        Ok(Some(Arc::new(Self {
            fleet,
            github: GitHub::new(settings.github.clone())?,
            model,
            store: Store::open(settings.database.as_deref())?,
            wake: Notify::new(),
            state: Mutex::default(),
            settings,
        })))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // No code panics while it holds the lock halfway through a change.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Look at the issues again and again, until the task is dropped.
    pub async fn watch(self: Arc<Self>) {
        let minutes = self.settings.triage_minutes;
        if minutes == 0 {
            self.wake.notified().await;
        }
        loop {
            let read = self.round().await;
            let wait = match (read, minutes) {
                (false, _) => RETRY,
                (true, 0) => Duration::MAX,
                (true, minutes) => Duration::from_secs(minutes * 60),
            };
            let _ = tokio::time::timeout(wait, self.wake.notified()).await;
        }
    }

    /// Start a round now. With `again`, it also judges what another prompt
    /// or model judged.
    pub fn look(&self, again: bool) {
        self.lock().again |= again;
        self.wake.notify_one();
    }

    /// Look at every project once. `false` when one could not be read.
    pub async fn round(&self) -> bool {
        let again = {
            let mut state = self.lock();
            state.running = Some(Progress { done: 0, total: 0 });
            std::mem::take(&mut state.again)
        };
        self.fleet.refresh().await;
        let mut errors = Vec::new();
        let mut read = true;
        for project in &self.settings.projects {
            let (taken, _) = self.fleet.taken();
            let looked = match sort(&self.github, project, &taken, &[]).await {
                Ok(sorted) => self.look_at(project, sorted, again).await,
                Err(e) => {
                    read = false;
                    Err(e)
                }
            };
            if let Err(e) = looked {
                errors.push(format!("{}: {e:#}", project.repo));
            }
        }
        let mut state = self.lock();
        state.running = None;
        state.errors = errors;
        read
    }

    async fn look_at(&self, project: &ProjectSettings, sorted: Sorted, again: bool) -> Result<()> {
        {
            let mut state = self.lock();
            let read = Read::of(&sorted);
            state.projects.insert(project.repo.clone(), read);
            state.read_at = Some(Utc::now());
        }
        let Ok(Some(model)) = &self.model else {
            return Ok(());
        };
        let changed = self.changed(project, model, sorted, again).await?;
        self.judge(project, model, changed).await
    }

    /// The issues that the model has to judge, with their comments.
    async fn changed(
        &self,
        project: &ProjectSettings,
        model: &Model,
        sorted: Sorted,
        again: bool,
    ) -> Result<Vec<Issue>> {
        let known = self.store.verdicts(&project.repo)?;
        let judge = model.id();
        let stale = |j: &Judged| again && j.judge != judge;
        let mut others = sorted.others;
        others.retain(|issue| {
            let known = known.get(&issue.number);
            known.is_none_or(|j| stale(j) || j.updated_at != issue.updated_at)
        });
        let mut issues = sorted.analyzed;
        issues.extend(with_comments(&self.github, others, &sorted.token, project).await?);
        let mut changed = Vec::new();
        for issue in issues {
            match known.get(&issue.number) {
                // Another label or a reaction does not change the answer.
                Some(j) if j.content == store::content(&issue) && !stale(j) => {
                    let updated_at = issue.updated_at;
                    let judged = Judged {
                        updated_at,
                        ..j.clone()
                    };
                    self.store.save(&project.repo, issue.number, &judged)?;
                }
                _ => changed.push(issue),
            }
        }
        Ok(changed)
    }

    async fn judge(
        &self,
        project: &ProjectSettings,
        model: &Model,
        issues: Vec<Issue>,
    ) -> Result<()> {
        if let Some(progress) = &mut self.lock().running {
            progress.total += issues.len();
        }
        let mut answers = stream::iter(issues)
            .map(|issue| self.judge_one(project, model, issue))
            .buffer_unordered(AT_ONCE);
        let mut failures = 0;
        let mut problem = None;
        while let Some(answer) = answers.next().await {
            if let Some(progress) = &mut self.lock().running {
                progress.done += 1;
            }
            match answer {
                Ok(()) => failures = 0,
                Err(e) => {
                    failures += 1;
                    problem = Some(e);
                }
            }
            if failures >= FAILURES {
                break;
            }
        }
        problem.map_or(Ok(()), |e| Err(e).context("some issues were not judged"))
    }

    async fn judge_one(
        &self,
        project: &ProjectSettings,
        model: &Model,
        issue: Issue,
    ) -> Result<()> {
        let limit = model.daily_limit();
        if !self.store.spend(limit)? {
            bail!("the limit of {limit} issues a day is reached (model.daily_limit)");
        }
        let judged = Judged {
            verdict: model.judge(project, &issue).await?,
            content: store::content(&issue),
            judge: model.id(),
            updated_at: issue.updated_at,
        };
        self.store.save(&project.repo, issue.number, &judged)
    }

    /// Keep what the person says about the suggestion for an issue. `false`
    /// when there is none.
    pub fn answer(&self, repo: &str, number: u64, answer: Answer) -> Result<bool> {
        let verdicts = self.store.verdicts(repo)?;
        let Some(judged) = verdicts.get(&number) else {
            return Ok(false);
        };
        self.store.answer(repo, number, judged, answer)?;
        Ok(true)
    }

    /// Add the label of the suggestion for an issue on GitHub. `suggestion` is
    /// what the person saw: another one since then is an error.
    pub async fn apply(&self, repo: &str, number: u64, suggestion: Suggestion) -> Result<()> {
        let project = self.settings.projects.iter().find(|p| p.repo == repo);
        let project = project.context("this project is not in the settings")?;
        let items = self.view()?.items;
        let mut items = items.iter();
        items
            .find(|i| i.repo == repo && i.number == number && i.suggestion == suggestion)
            .context("the suggestion is not the same any more")?;
        let label = match suggestion {
            Suggestion::Implement => &project.implement,
            Suggestion::Analyze => &project.analyze,
            Suggestion::Ask | Suggestion::Person => bail!("this suggestion has no label"),
        };
        if self.has_label(repo, number, label) {
            bail!("the issue already has the label {label}");
        }
        self.github.add_label(repo, number, label).await?;
        self.set_aside(repo, number, label);
        // The person agrees: a record of how good the suggestions are.
        self.answer(repo, number, Answer::Said(suggestion))?;
        Ok(())
    }

    fn has_label(&self, repo: &str, number: u64, label: &str) -> bool {
        let state = self.lock();
        let issues = state.projects.get(repo).map(|read| &read.issues);
        let issue = issues.and_then(|all| all.iter().find(|i| i.number == number));
        issue.is_some_and(|i| i.has_label(label))
    }

    /// Take an issue off the list, as the next round will.
    fn set_aside(&self, repo: &str, number: u64, label: &str) {
        if let Some(read) = self.lock().projects.get_mut(repo) {
            read.issues.retain(|i| i.number != number);
            let rule = format!("Has the label `{label}`");
            *read.set_aside.entry(rule).or_default() += 1;
        }
    }

    /// Take back the last answer about an issue.
    pub fn undo(&self, repo: &str, number: u64) -> Result<()> {
        self.store.undo(repo, number)
    }

    /// Show again what was hidden.
    pub fn show_again(&self) -> Result<()> {
        self.store.show_again()
    }

    pub fn view(&self) -> Result<BoardView> {
        let state = self.lock();
        let mut view = BoardView {
            running: state.running,
            read_at: state.read_at,
            errors: state.errors.clone(),
            ..BoardView::default()
        };
        match &self.model {
            Ok(model) => view.model = model.as_ref().map(|m| m.name().to_owned()),
            Err(e) => view.errors.push(e.clone()),
        }
        for project in &self.settings.projects {
            view.projects.push(ProjectView {
                repo: project.repo.clone(),
                implement: project.implement.clone(),
                analyze: project.analyze.clone(),
            });
            if let Some(read) = state.projects.get(&project.repo) {
                self.add(&mut view, &project.repo, read)?;
            }
        }
        // The sure ones first; those of a project stay together.
        view.items.sort_by_key(|item| item.confidence);
        Ok(view)
    }

    fn add(&self, view: &mut BoardView, repo: &str, read: &Read) -> Result<()> {
        for (rule, count) in &read.set_aside {
            *view.set_aside.entry(rule.clone()).or_default() += count;
        }
        let verdicts = self.store.verdicts(repo)?;
        let answers = self.store.answers(repo)?;
        let judge = self
            .model
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .map(Model::id);
        for issue in &read.issues {
            let Some(judged) = verdicts.get(&issue.number) else {
                view.unjudged += 1;
                continue;
            };
            // An answer counts until the issue changes.
            let given = answers.get(&issue.number);
            let given = given.filter(|g| g.content == judged.content);
            let said = match given.map(|g| g.answer) {
                Some(Answer::Later | Answer::Nothing) => {
                    view.hidden += 1;
                    continue;
                }
                Some(Answer::Said(suggestion)) => Some(suggestion),
                None => None,
            };
            view.outdated += usize::from(judge.as_ref().is_some_and(|j| *j != judged.judge));
            view.items.push(item(repo, issue, judged, said));
        }
        Ok(())
    }
}

fn item(repo: &str, issue: &Issue, judged: &Judged, said: Option<Suggestion>) -> Item {
    let verdict = &judged.verdict;
    let corrected = said.is_some_and(|s| s != verdict.suggestion);
    Item {
        repo: repo.to_owned(),
        number: issue.number,
        title: issue.title.clone(),
        url: issue.html_url.clone(),
        suggestion: said.unwrap_or(verdict.suggestion),
        confidence: verdict.confidence,
        reason: verdict.reason.clone(),
        missing: verdict.missing.clone(),
        corrected,
    }
}
