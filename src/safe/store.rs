//! What was merged together: the history on GitHub does not tell that one
//! click merged many.

use anyhow::{Context, Result};
use chrono::Utc;
use rusqlite::{Connection, params};
use std::{
    path::Path,
    sync::{Mutex, PoisonError},
    time::Duration,
};

/// Other parts of Auauah write to the same file.
const PATIENCE: Duration = Duration::from_secs(5);

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS merge_batches (id INTEGER PRIMARY KEY, at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS merge_batch_pulls (
    batch INTEGER NOT NULL REFERENCES merge_batches (id),
    reference TEXT NOT NULL,
    sha TEXT NOT NULL,
    action TEXT NOT NULL,
    at TEXT NOT NULL,
    PRIMARY KEY (batch, reference, action)
);
";

/// What Auauah did as the person.
#[derive(Clone, Copy, Debug)]
pub enum Action {
    Approved,
    Merged,
    AskedForRebase,
}

impl Action {
    const fn name(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::Merged => "merged",
            Self::AskedForRebase => "asked_for_rebase",
        }
    }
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
        db.busy_timeout(PATIENCE)?;
        db.execute_batch(SCHEMA)
            .context("cannot set up the database")?;
        Ok(Self { db: Mutex::new(db) })
    }

    /// Note that the person started a batch. Returns its number.
    pub fn start(&self) -> Result<i64> {
        let db = self.db.lock().unwrap_or_else(PoisonError::into_inner);
        db.execute(
            "INSERT INTO merge_batches (at) VALUES (?1)",
            [Utc::now().to_rfc3339()],
        )?;
        Ok(db.last_insert_rowid())
    }

    pub fn note(&self, batch: i64, reference: &str, sha: &str, action: Action) -> Result<()> {
        let db = self.db.lock().unwrap_or_else(PoisonError::into_inner);
        db.execute(
            "INSERT OR REPLACE INTO merge_batch_pulls (batch, reference, sha, action, at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                batch,
                reference,
                sha,
                action.name(),
                Utc::now().to_rfc3339()
            ],
        )?;
        Ok(())
    }
}
