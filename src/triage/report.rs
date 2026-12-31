//! The report about one project, in Markdown.

use super::{
    Triage,
    issues::Issue,
    model::{Confidence, Model, Suggestion, Verdict},
};
use crate::settings::ProjectSettings;
use std::{collections::BTreeMap, fmt::Write as _};

pub fn markdown(
    project: &ProjectSettings,
    triage: &Triage,
    model: Option<&Model>,
    warnings: &[String],
) -> String {
    let mut out = head(project, triage, model);
    for warning in warnings {
        let _ = writeln!(out, "\n**Note:** {}", plain(warning));
    }
    if !triage.judged.is_empty() {
        out += "\nTick the ones that you disagree with, and write what you would have said.\n";
    }
    suggestions(&mut out, project, &triage.judged);
    set_aside(&mut out, triage);
    not_judged(&mut out, triage, model.is_some());
    out
}

fn head(project: &ProjectSettings, triage: &Triage, model: Option<&Model>) -> String {
    let judged = triage.judged.len();
    let aside = triage.set_aside.len();
    let missed = triage.failed.len() + triage.left.len();
    let mut out = format!(
        "# Suggestions for {}\n\n{} open issues: {judged} judged, {aside} set aside by the \
         rules, {missed} not judged.\n",
        project.repo,
        judged + aside + missed,
    );
    if let Some(model) = model {
        let (sent, received) = model.tokens();
        let _ = writeln!(
            out,
            "Model: {}. Tokens in this run so far: {sent} in, {received} out.",
            model.name()
        );
    }
    out
}

fn not_judged(out: &mut String, triage: &Triage, model: bool) {
    if !triage.failed.is_empty() {
        out.push_str("\n## The model could not judge\n\n");
        for (issue, why) in &triage.failed {
            let _ = writeln!(out, "- {}: {}", link(issue), plain(why));
        }
    }
    if !triage.left.is_empty() {
        out.push_str("\n## Not judged\n\n");
        out.push_str(if model {
            "These are beyond `--limit`.\n\n"
        } else {
            "There is no `model` in the settings.\n\n"
        });
        for issue in &triage.left {
            let _ = writeln!(out, "- {}", link(issue));
        }
    }
}

fn suggestions(out: &mut String, project: &ProjectSettings, judged: &[(Issue, Verdict)]) {
    let sections = [
        (
            Suggestion::Implement,
            format!("Ready to implement: add `{}`", project.implement),
        ),
        (
            Suggestion::Analyze,
            format!("Needs analysis: add `{}`", project.analyze),
        ),
        (Suggestion::Ask, "Ask the reporter".to_owned()),
        (Suggestion::Person, "Leave to a person".to_owned()),
    ];
    for (suggestion, title) in sections {
        let mut found: Vec<_> = judged
            .iter()
            .filter(|(_, v)| v.suggestion == suggestion)
            .collect();
        if found.is_empty() {
            continue;
        }
        found.sort_by_key(|(_, v)| v.confidence);
        let _ = writeln!(out, "\n## {title} ({})\n", found.len());
        for (issue, verdict) in found {
            entry(out, issue, verdict);
        }
    }
}

fn entry(out: &mut String, issue: &Issue, verdict: &Verdict) {
    let sure = match verdict.confidence {
        Confidence::High => "sure",
        Confidence::Medium => "fairly sure",
        Confidence::Low => "not sure",
    };
    let reason = plain(&verdict.reason);
    let _ = writeln!(out, "- [ ] {} ({sure})  \n  {reason}", link(issue));
    for missing in &verdict.missing {
        let _ = writeln!(out, "  - {}", plain(missing));
    }
}

fn set_aside(out: &mut String, triage: &Triage) {
    if triage.set_aside.is_empty() {
        return;
    }
    let mut rules: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (issue, why) in &triage.set_aside {
        let detail = why.detail.as_deref();
        let detail = detail.map_or_else(String::new, |d| format!(" ({})", plain(d)));
        let number = format!("[#{}]({}){detail}", issue.number, issue.html_url);
        rules.entry(&why.rule).or_default().push(number);
    }
    out.push_str("\n## Set aside by the rules\n\n");
    for (rule, issues) in rules {
        let _ = writeln!(
            out,
            "- **{rule}** ({}): {}",
            issues.len(),
            issues.join(", ")
        );
    }
}

fn link(issue: &Issue) -> String {
    let title = plain(&issue.title);
    format!("[#{}]({}) {title}", issue.number, issue.html_url)
}

/// Text of other people or of the model on one line, without links, HTML or
/// what a terminal acts on.
pub fn plain(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut plain = String::with_capacity(text.len());
    for c in words.join(" ").chars().filter(|c| !c.is_control()) {
        if matches!(c, '[' | ']' | '<' | '>' | '\\') {
            plain.push('\\');
        }
        plain.push(c);
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_of_others_stays_text() {
        assert_eq!(
            plain("a\n# b \u{1b}[31m [x](http://y) <img>"),
            "a # b \\[31m \\[x\\](http://y) \\<img\\>"
        );
    }
}
