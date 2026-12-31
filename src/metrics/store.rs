//! What the metrics keep between two runs: the history of the pull requests,
//! which is read again only when one changed, and what the bots said about
//! the weeks that are over.

use super::{
    Read,
    bots::Insights,
    numbers::{Batches, Done},
    period::Period,
    pulls::Pull,
};
use crate::safe::store::SCHEMA as BATCHES;
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// Raised when `Pull` needs more of the history than it kept: everything is
/// read again.
const VERSION: i64 = 1;
/// The suggestions write to the same file.
const PATIENCE: Duration = Duration::from_secs(5);

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS metric_pulls (
    login TEXT NOT NULL,
    reference TEXT NOT NULL,
    version INTEGER NOT NULL,
    updated_at TEXT NOT NULL,
    pull TEXT NOT NULL,
    PRIMARY KEY (login, reference)
);
CREATE TABLE IF NOT EXISTS metric_bots (
    bot TEXT NOT NULL,
    first TEXT NOT NULL,
    last TEXT NOT NULL,
    insights TEXT NOT NULL,
    PRIMARY KEY (bot, first, last)
);
CREATE TABLE IF NOT EXISTS metric_reads (id INTEGER PRIMARY KEY CHECK (id = 1), read TEXT NOT NULL);
";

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
        // The batches are noted by another part, which may not have run yet.
        for schema in [SCHEMA, BATCHES] {
            db.execute_batch(schema)
                .context("cannot set up the database")?;
        }
        Ok(Self { db: Mutex::new(db) })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // Each call is one statement: a panic leaves nothing half done.
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep what the last read of GitHub left.
    pub fn save_read(&self, read: &Read) -> Result<()> {
        self.lock().execute(
            "INSERT OR REPLACE INTO metric_reads (id, read) VALUES (1, ?1)",
            [serde_json::to_string(read)?],
        )?;
        Ok(())
    }

    pub fn last_read(&self) -> Result<Option<Read>> {
        let db = self.lock();
        let read = db.query_row("SELECT read FROM metric_reads", [], |r| {
            r.get::<_, String>(0)
        });
        let read = read.optional()?.map(|r| serde_json::from_str(&r));
        Ok(read.transpose()?)
    }

    /// When each pull request that is kept for `login` had changed last.
    pub fn known(&self, login: &str) -> Result<HashMap<String, DateTime<Utc>>> {
        let db = self.lock();
        let mut found = db.prepare(
            "SELECT reference, updated_at FROM metric_pulls WHERE login = ?1 AND version = ?2",
        )?;
        let rows = found.query_map(params![login, VERSION], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save(&self, login: &str, pull: &Pull, updated_at: DateTime<Utc>) -> Result<()> {
        self.lock().execute(
            "INSERT OR REPLACE INTO metric_pulls (login, reference, version, updated_at, pull)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                login,
                pull.reference,
                VERSION,
                updated_at,
                serde_json::to_string(pull)?
            ],
        )?;
        Ok(())
    }

    pub fn pulls(&self, login: &str) -> Result<Vec<Pull>> {
        let db = self.lock();
        let mut found =
            db.prepare("SELECT pull FROM metric_pulls WHERE login = ?1 AND version = ?2")?;
        let rows = found.query_map(params![login, VERSION], |r| r.get::<_, String>(0))?;
        rows.map(|row| Ok(serde_json::from_str(&row?)?)).collect()
    }

    /// What was approved and merged together.
    pub fn batches(&self) -> Result<Batches> {
        let db = self.lock();
        let mut found = db.prepare(
            "SELECT p.reference, p.batch, b.at, p.action = 'merged', p.at
             FROM merge_batch_pulls p JOIN merge_batches b ON b.id = p.batch
             WHERE p.action IN ('approved', 'merged')",
        )?;
        let rows = found.query_map([], |r| {
            let done = Done {
                batch: r.get(1)?,
                asked_at: r.get(2)?,
                is_merge: r.get(3)?,
                at: r.get(4)?,
            };
            Ok((r.get::<_, String>(0)?, done))
        })?;
        let mut batches = Batches::new();
        for row in rows {
            let (reference, done) = row?;
            batches.entry(reference).or_default().push(done);
        }
        Ok(batches)
    }

    pub fn save_insights(&self, bot: &str, period: Period, said: &Insights) -> Result<()> {
        self.lock().execute(
            "INSERT OR REPLACE INTO metric_bots (bot, first, last, insights)
             VALUES (?1, ?2, ?3, ?4)",
            params![bot, period.first, period.last, serde_json::to_string(said)?],
        )?;
        Ok(())
    }

    /// What each bot said about `period`, those that are gone too.
    pub fn insights(&self, period: Period) -> Result<Vec<(String, Insights)>> {
        let db = self.lock();
        let mut found =
            db.prepare("SELECT bot, insights FROM metric_bots WHERE first = ?1 AND last = ?2")?;
        let rows = found.query_map(params![period.first, period.last], |r| {
            Ok((r.get(0)?, r.get::<_, String>(1)?))
        })?;
        rows.map(|row| {
            let (bot, said) = row?;
            Ok((bot, serde_json::from_str(&said)?))
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safe::store::{Action, Store as Noted};

    #[test]
    fn reads_what_the_batches_noted() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("auauah.db");
        let store = Store::open(Some(&file)).unwrap();
        assert!(store.batches().unwrap().is_empty());
        let noted = Noted::open(Some(&file)).unwrap();
        let batch = noted.start().unwrap();
        for action in [Action::Approved, Action::Merged, Action::AskedForRebase] {
            noted.note(batch, "o/a#1", "abc", action).unwrap();
        }
        let batches = store.batches().unwrap();
        // A request for a rebase is not a merge or an approval.
        let done = &batches["o/a#1"];
        let kinds: Vec<_> = done.iter().map(|d| (d.batch, d.is_merge)).collect();
        assert_eq!(kinds, [(batch, false), (batch, true)]);
        assert!(done.iter().all(|d| d.at >= d.asked_at));
    }
}
