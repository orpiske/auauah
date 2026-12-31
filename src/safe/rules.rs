//! What makes a pull request safe to merge without a closer look. Whatever is
//! not clearly safe is not.

use crate::pulls::facts::{Checks, Facts};
use serde::Serialize;
use std::collections::BTreeSet;

/// Why an update or a small documentation change is not offered.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Major,
    /// Versions that promise nothing, such as 0.x.
    Unstable,
    /// Dependabot does not say how large the update is.
    Unclear,
    /// Someone else has a commit on Dependabot's branch.
    Touched,
    Stranger,
    Failed,
    Running,
    NoChecks,
    Conflict,
    Discussed,
    /// The person cannot approve it, and the repository asks for an approval.
    Blocked,
    /// GitHub does not say yet whether it can be merged.
    Unknown,
}

impl Reason {
    pub const fn text(self) -> &'static str {
        match self {
            Self::Major => "Major update",
            Self::Unstable => "Update of a 0.x or preview version",
            Self::Unclear => "Update of unknown size",
            Self::Touched => "Update that someone else changed",
            Self::Stranger => "Documentation by someone not on your list",
            Self::Failed => "A check failed",
            Self::Running => "Checks still run",
            Self::NoChecks => "No checks ran",
            Self::Conflict => "Conflict, or behind its base branch",
            Self::Discussed => "A review waits for an answer",
            Self::Blocked => "Yours, and needs an approval",
            Self::Unknown => "GitHub does not know yet if it can be merged",
        }
    }
}

/// How large an update is.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Size {
    Patch,
    Minor,
}

/// A dependency, and the version that an update moves it to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Bump {
    pub name: String,
    pub version: String,
    pub size: Size,
}

/// Words that name a version before the real one.
const PREVIEWS: [&str; 10] = [
    "alpha",
    "beta",
    "rc",
    "cr",
    "milestone",
    "-m",
    ".m",
    "snapshot",
    "pre",
    "dev",
];

fn is_unstable(version: &str, size: Size) -> bool {
    let version = version.trim_start_matches('v').to_ascii_lowercase();
    let numbers = version.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let zero = match size {
        Size::Minor => version.starts_with("0."),
        Size::Patch => version.starts_with("0.0."),
    };
    // The numbers end with the `.` of `.m1`.
    let rest = version.len() - numbers.len();
    let rest = version.get(rest.saturating_sub(1)..).unwrap_or_default();
    zero || PREVIEWS.iter().any(|word| rest.contains(word))
}

/// An entry of the list that Dependabot adds to the message of its commit.
#[derive(Default)]
struct Entry<'a> {
    name: &'a str,
    version: &'a str,
    size: &'a str,
}

impl Entry<'_> {
    fn bump(&self) -> Result<Bump, Reason> {
        let size = match self.size {
            "version-update:semver-patch" => Size::Patch,
            "version-update:semver-minor" => Size::Minor,
            "version-update:semver-major" => return Err(Reason::Major),
            _ => return Err(Reason::Unclear),
        };
        if self.version.is_empty() {
            return Err(Reason::Unclear);
        }
        if is_unstable(self.version, size) {
            return Err(Reason::Unstable);
        }
        Ok(Bump {
            name: self.name.into(),
            version: self.version.into(),
            size,
        })
    }
}

fn entries(message: &str) -> Vec<Entry<'_>> {
    let list = message.split_once("updated-dependencies:");
    let list = list.map_or("", |(_, list)| list);
    let mut entries: Vec<Entry<'_>> = Vec::new();
    for line in list.lines().take_while(|line| line.trim() != "...") {
        let Some((field, value)) = line.trim().split_once(": ") else {
            continue;
        };
        let value = value.trim().trim_matches(['"', '\'']);
        if field == "- dependency-name" {
            entries.push(Entry {
                name: value,
                ..Entry::default()
            });
        } else if let Some(entry) = entries.last_mut() {
            match field {
                "dependency-version" => entry.version = value,
                "update-type" => entry.size = value,
                _ => {}
            }
        }
    }
    entries
}

/// The updates that the commit `message` of Dependabot names, if all of them
/// are small. Otherwise the worst thing about them.
pub fn updates(message: &str) -> Result<BTreeSet<Bump>, Reason> {
    let (mut bumps, mut worst) = (BTreeSet::new(), None);
    for entry in entries(message) {
        match entry.bump() {
            Ok(bump) => {
                bumps.insert(bump);
            }
            Err(reason) => worst = Some(worst.map_or(reason, |w: Reason| w.min(reason))),
        }
    }
    match worst {
        Some(reason) => Err(reason),
        None if bumps.is_empty() => Err(Reason::Unclear),
        None => Ok(bumps),
    }
}

/// Folders whose texts tell an agent or a program what to do.
const INSTRUCTIONS: [&str; 5] = ["prompts", "prompt", "skills", "agents", "commands"];
/// Files that do so, in lower case and without their ending.
const FOR_AGENTS: [&str; 7] = [
    "agents",
    "agent",
    "claude",
    "gemini",
    "skill",
    "copilot-instructions",
    "prompt",
];

/// Whether only people read the file at `path`.
pub fn is_doc(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let mut folders: Vec<&str> = path.split('/').collect();
    let file = folders.pop().unwrap_or_default();
    let Some((name, ending)) = file.rsplit_once('.') else {
        return false;
    };
    let hidden = |part: &str| part.starts_with('.');
    let guides = |f: &&str| hidden(f) || INSTRUCTIONS.contains(f);
    if hidden(file) || folders.iter().any(guides) || FOR_AGENTS.contains(&name) {
        return false;
    }
    match ending {
        "md" | "markdown" | "adoc" | "asciidoc" | "rst" => true,
        // Elsewhere it may be requirements.txt.
        "txt" => folders.contains(&"docs"),
        _ => false,
    }
}

/// The checks that passed, when nothing keeps `login` from merging the pull
/// request now. `own` is one of theirs.
pub fn judge(facts: &Facts, login: &str, own: bool) -> Result<BTreeSet<String>, Reason> {
    match facts.mergeable() {
        "dirty" | "behind" => return Err(Reason::Conflict),
        "blocked" if own => return Err(Reason::Blocked),
        // The approval may be all that is missing: GitHub decides.
        "clean" | "has_hooks" | "unstable" | "blocked" => {}
        _ => return Err(Reason::Unknown),
    }
    if facts.is_discussed(login) {
        return Err(Reason::Discussed);
    }
    match facts.checks() {
        Checks::Passed(names) => Ok(names),
        Checks::None => Err(Reason::NoChecks),
        Checks::Running => Err(Reason::Running),
        Checks::Failed => Err(Reason::Failed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(entries: &[(&str, &str, &str)]) -> String {
        let entries = entries.iter().map(|(name, version, size)| {
            format!(
                "- dependency-name: \"{name}\"\n  dependency-version: {version}\n  \
                 dependency-type: direct:production\n  update-type: version-update:semver-{size}\n"
            )
        });
        let entries: String = entries.collect();
        format!(
            "build: bump\n\n---\nupdated-dependencies:\n{entries}...\n\n\
             Signed-off-by: dependabot[bot] <support@github.com>"
        )
    }

    fn one(version: &str, size: &str) -> Result<Size, Reason> {
        let read = updates(&message(&[("a", version, size)]))?;
        Ok(read.first().unwrap().size)
    }

    #[test]
    fn small_updates_of_stable_versions_are_safe() {
        assert_eq!(one("1.55.0", "minor"), Ok(Size::Minor));
        assert_eq!(one("0.1.95", "patch"), Ok(Size::Patch));
        assert_eq!(one("7.7.1.202607240634-r", "minor"), Ok(Size::Minor));
        assert_eq!(one("4.2.0.Final", "patch"), Ok(Size::Patch));
        assert_eq!(one("6.0.0", "major"), Err(Reason::Major));
        // parking_lot 0.12 to 0.13 broke its users.
        for (version, size) in [
            ("0.13.0", "minor"),
            ("0.0.4", "patch"),
            ("1.25.0-beta35", "minor"),
            ("4.0.0.M2", "minor"),
            ("2.0.0-rc.1", "patch"),
        ] {
            assert_eq!(one(version, size), Err(Reason::Unstable), "{version}");
        }
    }

    #[test]
    fn a_group_is_as_safe_as_its_worst_update() {
        let both = updates(&message(&[
            ("@a/b", "1.2.0", "minor"),
            ("c", "2.0.1", "patch"),
        ]));
        let both = both.unwrap();
        assert!(
            both.iter()
                .any(|b| b.name == "@a/b" && b.version == "1.2.0")
        );
        assert_eq!(both.len(), 2);
        let mixed = [
            ("a", "0.2.0", "minor"),
            ("b", "3.0.0", "major"),
            ("c", "1.0.1", "patch"),
        ];
        assert_eq!(updates(&message(&mixed)), Err(Reason::Major));
        assert_eq!(
            updates("build: bump a from 1.0.0 to 1.0.1"),
            Err(Reason::Unclear)
        );
        assert_eq!(one("1.0.1", "unknown"), Err(Reason::Unclear));
    }

    #[test]
    fn a_text_that_guides_an_agent_is_not_documentation() {
        for doc in [
            "README.md",
            "docs/a/start.adoc",
            "docs/notes.txt",
            "CHANGELOG.md",
        ] {
            assert!(is_doc(doc), "{doc}");
        }
        for other in [
            "AGENTS.md",
            "web/CLAUDE.md",
            "prompts/step.md",
            "plugin/skills/x/SKILL.md",
            ".github/pull_request_template.md",
            "requirements.txt",
            "docs/conf.py",
            "docs/page.mdx",
            "LICENSE",
        ] {
            assert!(!is_doc(other), "{other}");
        }
    }
}
