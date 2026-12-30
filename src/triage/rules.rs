//! What needs no judgment: the issues with an owner, and those that wait.

use super::{
    issues::{Issue, Open},
    references::{self, CLOSES, NEEDS},
};
use crate::{
    github::{self, Taken},
    settings::ProjectSettings,
};
use std::collections::{BTreeMap, BTreeSet};

/// How the comment with an analysis by Amaru starts.
const ANALYSIS: &str = "Amaru's analysis of this issue";

/// Why there is nothing to suggest for an issue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetAside {
    /// The rule, which many issues share.
    pub rule: String,
    /// Whom or what this one waits for.
    pub detail: Option<String>,
}

impl SetAside {
    fn new(rule: impl Into<String>, detail: impl Into<Option<String>>) -> Self {
        Self {
            rule: rule.into(),
            detail: detail.into(),
        }
    }
}

/// What the rules know about a project.
#[derive(Debug)]
pub struct Known<'a> {
    project: &'a ProjectSettings,
    taken: &'a Taken,
    open: BTreeSet<u64>,
    /// The open pull request that closes each issue.
    closed_by: BTreeMap<u64, u64>,
}

impl<'a> Known<'a> {
    pub fn new(project: &'a ProjectSettings, open: &Open, taken: &'a Taken) -> Self {
        let closed_by = open.pulls.iter().flat_map(|pull| {
            let issues = references::after(CLOSES, pull.text(), &project.repo);
            issues.into_iter().map(|issue| (issue, pull.number))
        });
        Self {
            project,
            taken,
            closed_by: closed_by.collect(),
            open: open.issues.iter().map(|i| i.number).collect(),
        }
    }

    /// Why `issue` needs no suggestion, if a rule says so.
    pub fn settles(&self, issue: &Issue) -> Option<SetAside> {
        if let Some(bot) = github::key(&issue.html_url).and_then(|k| self.taken.get(&k)) {
            return Some(SetAside::new("A bot has a ticket", bot.clone()));
        }
        if let Some(pull) = self.closed_by.get(&issue.number) {
            let detail = format!("#{pull}");
            return Some(SetAside::new("An open pull request closes it", detail));
        }
        if let Some(person) = issue.assignees.first() {
            return Some(SetAside::new("Assigned", person.login.clone()));
        }
        let labels = self.project.skip.iter().chain([&self.project.implement]);
        for label in labels {
            if issue.has_label(label) {
                return Some(SetAside::new(format!("Has the label `{label}`"), None));
            }
        }
        if issue
            .sub_issues_summary
            .as_ref()
            .is_some_and(|s| s.total > 0)
        {
            return Some(SetAside::new("Has sub-issues", None));
        }
        self.waits_for_issue(issue)
    }

    fn waits_for_issue(&self, issue: &Issue) -> Option<SetAside> {
        const RULE: &str = "Depends on an open issue";
        let named = references::after(NEEDS, issue.text(), &self.project.repo);
        let mut named = named.into_iter().filter(|n| *n != issue.number);
        if let Some(first) = named.find(|n| self.open.contains(n)) {
            return Some(SetAside::new(RULE, format!("#{first}")));
        }
        let summary = issue.issue_dependencies_summary.as_ref();
        let blocked = summary.is_some_and(|s| s.blocked_by > 0);
        blocked.then(|| SetAside::new(RULE, None))
    }

    /// Whether an analysis was asked for and is not there yet. Needs the
    /// comments of `issue`.
    pub fn waits_for_analysis(&self, issue: &Issue) -> Option<SetAside> {
        let bodies = issue.comments.iter().filter_map(|c| c.body.as_deref());
        let there = bodies.into_iter().any(|b| b.starts_with(ANALYSIS));
        let label = &self.project.analyze;
        (issue.has_label(label) && !there).then(|| SetAside::new("Waits for its analysis", None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::triage::issues::{Comment, Label, SubIssues, User};

    fn issue(number: u64) -> Issue {
        Issue {
            number,
            html_url: format!("https://github.com/o/a/issues/{number}"),
            ..Issue::default()
        }
    }

    fn labelled(number: u64, name: &str) -> Issue {
        let labels = vec![Label { name: name.into() }];
        Issue {
            labels,
            ..issue(number)
        }
    }

    fn with_body(number: u64, body: &str) -> Issue {
        Issue {
            body: Some(body.into()),
            ..issue(number)
        }
    }

    fn rule_for(issue: &Issue) -> Option<String> {
        let project = ProjectSettings {
            skip: vec!["hold".into()],
            ..ProjectSettings::new("o/a")
        };
        let open = Open {
            issues: vec![issue.clone(), self::issue(50)],
            pulls: vec![with_body(60, "Fixes #6")],
        };
        let taken = Taken::from([("o/a#5".into(), "bot".into())]);
        let known = Known::new(&project, &open, &taken);
        let why = known
            .settles(issue)
            .or_else(|| known.waits_for_analysis(issue))?;
        let detail = why.detail.map(|d| format!(": {d}")).unwrap_or_default();
        Some(why.rule + &detail)
    }

    #[test]
    fn an_issue_with_an_owner_is_set_aside() {
        let assigned = Issue {
            assignees: vec![User {
                login: "ann".into(),
            }],
            ..issue(1)
        };
        assert_eq!(rule_for(&assigned).unwrap(), "Assigned: ann");
        assert_eq!(rule_for(&issue(5)).unwrap(), "A bot has a ticket: bot");
        assert_eq!(
            rule_for(&issue(6)).unwrap(),
            "An open pull request closes it: #60"
        );
        assert_eq!(
            rule_for(&labelled(1, "Needs-Implementation")).unwrap(),
            "Has the label `needs-implementation`"
        );
        assert_eq!(rule_for(&labelled(1, "bug")), None);
    }

    #[test]
    fn an_issue_that_waits_is_set_aside() {
        assert_eq!(
            rule_for(&labelled(1, "hold")).unwrap(),
            "Has the label `hold`"
        );
        let parent = Issue {
            sub_issues_summary: Some(SubIssues { total: 2 }),
            ..issue(1)
        };
        assert_eq!(rule_for(&parent).unwrap(), "Has sub-issues");
        assert_eq!(
            rule_for(&with_body(1, "Depends on #40 and #50")).unwrap(),
            "Depends on an open issue: #50"
        );
        assert_eq!(rule_for(&with_body(1, "Depends on #40, #1")), None);
    }

    #[test]
    fn an_analysis_ends_the_wait_for_it() {
        let mut asked = labelled(1, "needs-analysis");
        assert_eq!(rule_for(&asked).unwrap(), "Waits for its analysis");
        asked.comments = vec![Comment {
            body: Some("Amaru's analysis of this issue:\n\nx".into()),
            ..Comment::default()
        }];
        assert_eq!(rule_for(&asked), None);
    }
}
