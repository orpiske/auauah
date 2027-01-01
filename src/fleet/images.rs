//! The images that the person named on the page: `amaru-bot` does not keep
//! the one it was given, and a later start needs it again.

use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use std::{collections::BTreeMap, path::Path, time::Duration};

/// Other parts of Auauah write to the same file.
const PATIENCE: Duration = Duration::from_secs(5);
/// `bot` is the name over all the machines.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS bot_images (bot TEXT PRIMARY KEY, image TEXT NOT NULL);
";

#[derive(Debug)]
pub(super) struct Images {
    db: Connection,
    known: BTreeMap<String, String>,
}

impl Images {
    /// Those in the database at `path`; none, and kept in memory, without it.
    pub(super) fn open(path: Option<&Path>) -> Result<Self> {
        let db = match path {
            None => Connection::open_in_memory()?,
            Some(path) => Connection::open(path)
                .with_context(|| format!("cannot open the database {}", path.display()))?,
        };
        db.busy_timeout(PATIENCE)?;
        db.execute_batch(SCHEMA)
            .context("cannot set up the database")?;
        let known = {
            let mut query = db.prepare("SELECT bot, image FROM bot_images")?;
            let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        Ok(Self { db, known })
    }

    pub(super) fn of(&self, bot: &str) -> Option<&str> {
        self.known.get(bot).map(String::as_str)
    }

    pub(super) fn keep(&mut self, bot: &str, image: &str) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO bot_images (bot, image) VALUES (?1, ?2)",
            params![bot, image],
        )?;
        self.known.insert(bot.to_owned(), image.to_owned());
        Ok(())
    }
}
