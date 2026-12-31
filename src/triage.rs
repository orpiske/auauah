//! Suggestions for the open issues of a project: which are ready for a bot,
//! which need an analysis, and which need a person. It only reads.

mod board;
mod issues;
mod model;
mod references;
mod report;
mod rules;
mod store;

use crate::{
    fleet::Fleet,
    github::{GitHub, Taken},
    settings::{ProjectSettings, Settings},
};
use anyhow::{Context, Result};
pub use board::{Board, BoardView};
use futures::{StreamExt, TryStreamExt, stream};
use issues::Issue;
pub use model::Suggestion;
use model::{Model, Verdict};
pub(crate) use report::plain;
use rules::{Known, SetAside};
pub use store::Answer;

/// The prompt used when the settings name none.
pub const PROMPT: &str = include_str!("../prompts/triage.md");
/// Issues read or judged at the same time.
const AT_ONCE: usize = 4;

/// Which issues to look at.
#[derive(Clone, Debug)]
pub struct Scope {
    /// Issues sent to the model at most, the newest first.
    pub limit: usize,
    /// Only these issues; all of them when empty.
    pub only: Vec<u64>,
}

/// What was found out about one project.
#[derive(Debug, Default)]
struct Triage {
    judged: Vec<(Issue, Verdict)>,
    set_aside: Vec<(Issue, SetAside)>,
    /// Those the model could not judge, and why.
    failed: Vec<(Issue, String)>,
    /// Those beyond the limit, or all when there is no model.
    left: Vec<Issue>,
}

/// Everything the projects have in common.
#[derive(Debug)]
pub struct Triager {
    github: GitHub,
    model: Option<Model>,
    taken: Taken,
    /// Why the bots could not be asked for their tickets.
    warnings: Vec<String>,
}

impl Triager {
    pub async fn new(settings: Settings) -> Result<Self> {
        let model = Model::from(&settings)?;
        let github = GitHub::new(settings.github.clone())?;
        let fleet = Fleet::new(settings)?;
        fleet.refresh().await;
        let (taken, warnings) = fleet.taken();
        Ok(Self {
            github,
            model,
            taken,
            warnings,
        })
    }

    /// The report about `project`, in Markdown.
    pub async fn report(&self, project: &ProjectSettings, scope: &Scope) -> Result<String> {
        let triage = self.triage(project, scope).await;
        let triage = triage.with_context(|| project.repo.clone())?;
        let model = self.model.as_ref();
        Ok(report::markdown(project, &triage, model, &self.warnings))
    }

    async fn triage(&self, project: &ProjectSettings, scope: &Scope) -> Result<Triage> {
        let sorted = sort(&self.github, project, &self.taken, &scope.only).await?;
        let mut triage = Triage {
            set_aside: sorted.set_aside,
            ..Triage::default()
        };
        let (mut ready, mut others) = (sorted.analyzed, sorted.others);
        let limit = self.model.as_ref().map_or(0, |_| scope.limit);
        triage.left = ready.split_off(limit.min(ready.len()));
        let room = (limit - ready.len()).min(others.len());
        triage.left.extend(others.split_off(room));
        ready.extend(with_comments(&self.github, others, &sorted.token, project).await?);
        self.judge(project, ready, &mut triage).await;
        Ok(triage)
    }

    async fn judge(&self, project: &ProjectSettings, issues: Vec<Issue>, triage: &mut Triage) {
        let Some(model) = &self.model else { return };
        let total = issues.len();
        let mut answers = stream::iter(issues)
            .map(async |issue| (model.judge(project, &issue).await, issue))
            .buffered(AT_ONCE)
            .enumerate();
        while let Some((done, (answer, issue))) = answers.next().await {
            eprintln!("{}: {} of {total} judged", project.repo, done + 1);
            match answer {
                Ok(verdict) => triage.judged.push((issue, verdict)),
                Err(e) => triage.failed.push((issue, format!("{e:#}"))),
            }
        }
    }
}

/// The open issues of a project, sorted by the rules.
struct Sorted {
    /// The token that read them.
    token: String,
    set_aside: Vec<(Issue, SetAside)>,
    /// Those with an analysis, and with their comments.
    analyzed: Vec<Issue>,
    /// The others, without comments.
    others: Vec<Issue>,
}

/// Read the open issues of `project`, only those in `only` unless it is empty.
async fn sort(
    github: &GitHub,
    project: &ProjectSettings,
    taken: &Taken,
    only: &[u64],
) -> Result<Sorted> {
    let token = github.token().await?;
    let mut open = issues::open(github, &token, &project.repo).await?;
    let known = Known::new(project, &open, taken);
    open.issues
        .retain(|i| only.is_empty() || only.contains(&i.number));
    let (mut set_aside, rest) = apart(open.issues, |i| known.settles(i));
    // The label stays when the analysis is there: only the comments tell
    // whether the issue still waits for it.
    let (labelled, others) = rest
        .into_iter()
        .partition(|i| i.has_label(&project.analyze));
    let labelled = with_comments(github, labelled, &token, project).await?;
    let (waiting, analyzed) = apart(labelled, |i| known.waits_for_analysis(i));
    set_aside.extend(waiting);
    Ok(Sorted {
        token,
        set_aside,
        analyzed,
        others,
    })
}

async fn with_comments(
    github: &GitHub,
    issues: Vec<Issue>,
    token: &str,
    project: &ProjectSettings,
) -> Result<Vec<Issue>> {
    stream::iter(issues)
        .map(|issue| issue.with_comments(github, token, &project.repo))
        .buffered(AT_ONCE)
        .try_collect()
        .await
}

/// Those that `rule` sets aside, and the others.
fn apart(
    issues: Vec<Issue>,
    rule: impl Fn(&Issue) -> Option<SetAside>,
) -> (Vec<(Issue, SetAside)>, Vec<Issue>) {
    let mut aside = Vec::new();
    let mut others = Vec::new();
    for issue in issues {
        match rule(&issue) {
            Some(why) => aside.push((issue, why)),
            None => others.push(issue),
        }
    }
    (aside, others)
}
