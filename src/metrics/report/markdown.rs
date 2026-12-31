//! The report as Markdown.

use super::{Look, Report, value, words::Unit};
use crate::triage::plain;
use std::fmt::Write as _;

impl Report {
    pub fn markdown(&self) -> String {
        let so_far = if self.so_far { ", so far" } else { "" };
        let mut out = format!("# Your numbers, {}{so_far}\n\n", self.label);
        out += &self.summary.join(" ");
        out.push('\n');
        self.metrics(&mut out);
        self.by_project(&mut out);
        self.by_bot(&mut out);
        self.worth_a_look(&mut out);
        self.how(&mut out);
        out
    }

    fn metrics(&self, out: &mut String) {
        let _ = writeln!(
            out,
            "\n## Numbers\n\n| Metric | This period | {} | Usual | |\n| --- | ---: | ---: | ---: | --- |",
            self.before
        );
        for row in &self.rows {
            let cell = |v| value(row.unit, v);
            let (now, before, usual) = (cell(row.now), cell(row.before), cell(row.usual));
            let _ = writeln!(
                out,
                "| {} | {now} | {before} | {usual} | {} |",
                row.label, row.note
            );
        }
    }

    fn by_project(&self, out: &mut String) {
        if self.projects.is_empty() {
            return;
        }
        out.push_str(
            "\n## Projects\n\n| Project | Yours merged | Merged for others | Updates | Reviewed | Wait for you |\n\
             | --- | ---: | ---: | ---: | ---: | ---: |\n",
        );
        for p in &self.projects {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} |",
                p.repo,
                p.merged_own,
                p.merged_others,
                p.merged_updates,
                p.reviewed,
                value(Unit::Time, p.wait)
            );
        }
    }

    fn by_bot(&self, out: &mut String) {
        if self.bots.is_empty() {
            return;
        }
        out.push_str(
            "\n## Bots\n\n| Bot | Merged | Without your help | Waited for you | Cost |\n\
             | --- | ---: | ---: | ---: | ---: |\n",
        );
        for b in &self.bots {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} |",
                plain(&b.name),
                b.merged,
                b.unattended,
                value(Unit::Time, b.wait),
                value(Unit::Usd, (b.sessions > b.unpriced).then_some(b.usd))
            );
        }
    }

    fn worth_a_look(&self, out: &mut String) {
        if self.look.is_empty() {
            return;
        }
        out.push_str("\n## Worth a look\n\n");
        for Look {
            reference,
            title,
            url,
            why,
        } in &self.look
        {
            let _ = writeln!(
                out,
                "- [{reference}]({url}) {}  \n  {}",
                plain(title),
                plain(why)
            );
        }
    }

    fn how(&self, out: &mut String) {
        out.push_str(
            "\n## How it was counted\n\n\
             - A touch is a review, a comment, a merge or an answer to a bot. What you do on one pull \
             request within 10 minutes is one touch, and so is a batch of merges. What says that an AI wrote it is none.\n\
             - Waits and times are medians, with nights and weekends. \"Usual\" is the median of the \
             four weeks before.\n\
             - Rework is a merged pull request that a fix or a revert names within 14 days.\n\
             - Updates of dependencies are only in their own column.\n",
        );
        for note in &self.notes {
            let _ = writeln!(out, "- {}", plain(note));
        }
    }
}
