//! What Auauah remembers about issues between two runs: the model's
//! suggestions and the person's answers to them.

use super::{
    issues::Issue,
    model::{Suggestion, Verdict},
};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS verdicts (
    repo TEXT NOT NULL,
    number INTEGER NOT NULL,
    content TEXT NOT NULL,
    judge TEXT NOT NULL,
    updated_at TEXT,
    verdict TEXT NOT NULL,
    PRIMARY KEY (repo, number)
);
CREATE TABLE IF NOT EXISTS answers (
    id INTEGER PRIMARY KEY,
    repo TEXT NOT NULL,
    number INTEGER NOT NULL,
    content TEXT NOT NULL,
    suggested TEXT NOT NULL,
    answer TEXT NOT NULL,
    at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS calls (day TEXT PRIMARY KEY, count INTEGER NOT NULL);
";

/// A suggestion, and what it was made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judged {
    pub verdict: Verdict,
    /// The hash of the issue's text and comments.
    pub content: String,
    /// The model and the prompt, as `Model::id` gives them.
    pub judge: String,
    /// When the issue had changed last.
    pub updated_at: Option<DateTime<Utc>>,
}

/// What the person said about a suggestion.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// Hide it until the issue changes.
    Later,
    /// There is nothing to do for the issue.
    Nothing,
    /// This would have been right.
    #[serde(untagged)]
    Said(Suggestion),
}

/// An answer, and the content of the issue it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    pub answer: Answer,
    pub content: String,
}

#[derive(Debug)]
pub struct Store {
    db: Mutex<Connection>,
}

impl Store {
    /// The database at `path`; one in memory without it.
    pub fn open(path: Option<&Path>) -> Result<Self> {
        let db = match path {
            None => Connection::open_in_memory()?,
            Some(path) => Connection::open(path)
                .with_context(|| format!("cannot open the database {}", path.display()))?,
        };
        db.execute_batch(SCHEMA)
            .context("cannot set up the database")?;
        Ok(Self { db: Mutex::new(db) })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // Each change is one statement: a panic leaves none halfway.
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn verdicts(&self, repo: &str) -> Result<HashMap<u64, Judged>> {
        let db = self.lock();
        let mut query = db.prepare_cached(
            "SELECT number, content, judge, updated_at, verdict FROM verdicts WHERE repo = ?1",
        )?;
        let rows = query.query_map([repo], |row| {
            let judged = (row.get(1)?, row.get(2)?, row.get::<_, Option<String>>(3)?);
            Ok((row.get(0)?, judged, row.get::<_, String>(4)?))
        })?;
        rows.map(|row| {
            let (number, (content, judge, updated_at), verdict) = row?;
            let judged = Judged {
                verdict: read(&verdict)?,
                content,
                judge,
                updated_at: updated_at.and_then(|at| at.parse().ok()),
            };
            Ok((number, judged))
        })
        .collect()
    }

    pub fn save(&self, repo: &str, number: u64, judged: &Judged) -> Result<()> {
        self.lock().execute(
            "INSERT OR REPLACE INTO verdicts (repo, number, content, judge, updated_at, verdict)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                repo,
                number,
                judged.content,
                judged.judge,
                judged.updated_at.map(|at| at.to_rfc3339()),
                serde_json::to_string(&judged.verdict)?,
            ],
        )?;
        Ok(())
    }

    /// The newest answer for each issue.
    pub fn answers(&self, repo: &str) -> Result<HashMap<u64, Given>> {
        let db = self.lock();
        let mut query = db.prepare_cached(
            "SELECT number, content, answer FROM answers WHERE repo = ?1 ORDER BY id",
        )?;
        let rows = query.query_map([repo], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?))
        })?;
        rows.map(|row| {
            let (number, content, answer) = row?;
            let answer = read(&answer)?;
            Ok((number, Given { answer, content }))
        })
        .collect()
    }

    /// Keep `answer`, with the suggestion it is about: together they tell how
    /// good the prompt is.
    pub fn answer(&self, repo: &str, number: u64, judged: &Judged, answer: Answer) -> Result<()> {
        self.lock().execute(
            "INSERT INTO answers (repo, number, content, suggested, answer, at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                repo,
                number,
                judged.content,
                serde_json::to_string(&judged.verdict.suggestion)?,
                serde_json::to_string(&answer)?,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    /// Forget the last answer for an issue; the one before counts again.
    pub fn undo(&self, repo: &str, number: u64) -> Result<()> {
        self.lock().execute(
            "DELETE FROM answers WHERE id =
             (SELECT max(id) FROM answers WHERE repo = ?1 AND number = ?2)",
            params![repo, number],
        )?;
        Ok(())
    }

    /// Show again what was hidden. The answers stay, as a record of how good
    /// the suggestions are, but count for no content any more.
    pub fn show_again(&self) -> Result<()> {
        let later = serde_json::to_string(&Answer::Later)?;
        let nothing = serde_json::to_string(&Answer::Nothing)?;
        self.lock().execute(
            "UPDATE answers SET content = '' WHERE answer IN (?1, ?2)",
            [later, nothing],
        )?;
        Ok(())
    }

    /// Count one more issue for the model today, unless `limit` is reached.
    pub fn spend(&self, limit: u64) -> Result<bool> {
        let today = Utc::now().date_naive().to_string();
        let count = self.lock().query_row(
            "INSERT INTO calls (day, count) SELECT ?1, 1 WHERE ?2 > 0
             ON CONFLICT (day) DO UPDATE SET count = count + 1 WHERE count < ?2
             RETURNING count",
            params![today, limit],
            |row| row.get::<_, u64>(0),
        );
        Ok(count.optional()?.is_some())
    }
}

fn read<T: DeserializeOwned>(json: &str) -> Result<T> {
    serde_json::from_str(json).context("cannot read the database")
}

/// The hash of what the model reads of `issue`, comments included.
pub fn content(issue: &Issue) -> String {
    let comments = issue.comments.iter().filter_map(|c| c.body.as_deref());
    hash(
        [issue.title.as_str(), issue.text()]
            .into_iter()
            .chain(comments),
    )
}

pub fn hash<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part.len().to_le_bytes());
        hash.update(part);
    }
    let digest = hash.finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::triage::model::Confidence;

    fn judged() -> Judged {
        Judged {
            verdict: Verdict {
                suggestion: Suggestion::Implement,
                confidence: Confidence::High,
                reason: "r".into(),
                missing: vec!["m".into()],
            },
            content: "c".into(),
            judge: "j".into(),
            updated_at: "2026-12-30T10:00:00Z".parse().ok(),
        }
    }

    #[test]
    fn keeps_suggestions_and_answers_in_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.db");
        let store = Store::open(Some(&path)).unwrap();
        store.save("o/a", 1, &judged()).unwrap();
        for answer in [Answer::Said(Suggestion::Ask), Answer::Nothing] {
            store.answer("o/a", 1, &judged(), answer).unwrap();
        }
        store.answer("o/a", 2, &judged(), Answer::Later).unwrap();
        drop(store);
        let store = Store::open(Some(&path)).unwrap();
        assert_eq!(store.verdicts("o/a").unwrap()[&1], judged());
        assert!(store.verdicts("o/b").unwrap().is_empty());
        let answers = store.answers("o/a").unwrap();
        assert_eq!(answers[&1].answer, Answer::Nothing);
        assert_eq!(answers[&2].answer, Answer::Later);
        store.show_again().unwrap();
        let answers = store.answers("o/a").unwrap();
        assert!(answers.values().all(|given| given.content.is_empty()));
        store.undo("o/a", 1).unwrap();
        let before = store.answers("o/a").unwrap()[&1].answer;
        assert_eq!(before, Answer::Said(Suggestion::Ask));
    }

    #[test]
    fn stops_at_the_limit_of_the_day() {
        let store = Store::open(None).unwrap();
        let spent = [2, 2, 2, 3].map(|limit| store.spend(limit).unwrap());
        assert_eq!(spent, [true, true, false, true]);
        assert!(!Store::open(None).unwrap().spend(0).unwrap());
    }
}
