//! Suggestions for the open issues of a project: which are ready for a bot,
//! which need an analysis, and which need a person. It only reads.

mod issues;
mod model;
mod references;
mod report;
mod rules;

use crate::{
    fleet::Fleet,
    github::{GitHub, Taken},
    settings::{ProjectSettings, Settings},
};
use anyhow::{Context, Result};
use futures::{StreamExt, TryStreamExt, stream};
use issues::Issue;
use model::{Model, Verdict};
use rules::{Known, SetAside};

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
        let prompt = settings.prompt_text()?;
        let model = settings.model.clone();
        let model = model.map(|m| Model::new(m, &prompt)).transpose()?;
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
        let token = self.github.token().await?;
        let mut open = issues::open(&self.github, &token, &project.repo).await?;
        let known = Known::new(project, &open, &self.taken);
        open.issues
            .retain(|i| scope.only.is_empty() || scope.only.contains(&i.number));
        let (set_aside, rest) = apart(open.issues, |i| known.settles(i));
        let mut triage = Triage {
            set_aside,
            ..Triage::default()
        };
        // The label stays when the analysis is there: only the comments tell
        // whether the issue still waits for it.
        let (labelled, mut others): (Vec<_>, Vec<_>) = rest
            .into_iter()
            .partition(|i| i.has_label(&project.analyze));
        let labelled = self.with_comments(labelled, &token, project).await?;
        let (waiting, mut ready) = apart(labelled, |i| known.waits_for_analysis(i));
        triage.set_aside.extend(waiting);
        let limit = self.model.as_ref().map_or(0, |_| scope.limit);
        triage.left = ready.split_off(limit.min(ready.len()));
        let room = (limit - ready.len()).min(others.len());
        triage.left.extend(others.split_off(room));
        ready.extend(self.with_comments(others, &token, project).await?);
        self.judge(project, ready, &mut triage).await;
        Ok(triage)
    }

    async fn with_comments(
        &self,
        issues: Vec<Issue>,
        token: &str,
        project: &ProjectSettings,
    ) -> Result<Vec<Issue>> {
        stream::iter(issues)
            .map(|issue| issue.with_comments(&self.github, token, &project.repo))
            .buffered(AT_ONCE)
            .try_collect()
            .await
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
