//! The issues that a text names after words such as "depends on".

use crate::github;

/// Words before an issue that has to be done first.
pub const NEEDS: &[&str] = &["depends on", "blocked by"];
/// Words with which GitHub links a pull request to the issue it closes.
pub const CLOSES: &[&str] = &[
    "close", "closes", "closed", "fix", "fixes", "fixed", "resolve", "resolves", "resolved",
];

/// The issues of `repo` named right after one of `words` in `text`.
pub fn after(words: &[&str], text: &str, repo: &str) -> Vec<u64> {
    let text = text.to_ascii_lowercase();
    let repo = repo.to_ascii_lowercase();
    let mut found = Vec::new();
    for line in text.lines() {
        for word in words {
            for (at, _) in line.match_indices(word) {
                let before = line.get(..at).unwrap_or_default();
                let rest = line.get(at + word.len()..).unwrap_or_default();
                let whole = !before.ends_with(char::is_alphanumeric)
                    && !rest.starts_with(char::is_alphanumeric);
                if whole {
                    found.extend(leading(rest, &repo));
                }
            }
        }
    }
    found
}

/// The issues of `repo` in the list that `text` starts with. One of another
/// repository is passed over; any other word ends the list.
fn leading(text: &str, repo: &str) -> Vec<u64> {
    let mut found = Vec::new();
    for word in text.split([' ', '\t', ',']) {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '#');
        if matches!(word, "" | "and" | "issue" | "issues") {
            continue;
        }
        let key = github::key(word).unwrap_or_else(|| word.to_owned());
        let Some((of, number)) = key.split_once('#') else {
            break;
        };
        let Ok(number) = number.parse() else { break };
        if of.is_empty() || of == repo {
            found.push(number);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_issues_a_text_depends_on() {
        let needs = |text| after(NEEDS, text, "O/a");
        assert_eq!(needs("Depends on #3, #4 and o/a#5. See #6"), [3, 4, 5]);
        assert_eq!(needs("- Blocked by: o/b#7: x\n- blocked by O/A#8: y"), [8]);
        assert_eq!(
            needs("depends on https://github.com/o/a/issues/9 (#10)"),
            [9, 10]
        );
        assert!(needs("It depends on the weather, #3").is_empty());
    }

    #[test]
    fn finds_the_issues_a_pull_request_closes() {
        let closes = |text| after(CLOSES, text, "o/a");
        assert_eq!(closes("Fixes #1\nCloses: #2"), [1, 2]);
        assert!(closes("prefix #1, fixing #2, part of #3").is_empty());
    }
}
