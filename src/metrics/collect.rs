//! Reads from GitHub what the metrics need, and keeps it. A pull request
//! that did not change since the last time is not read again.

use super::{
    Progress,
    pulls::{Found, Pull, Search, User, history},
    store::Store,
};
use crate::github::{GitHub, reference};
use anyhow::Result;
use chrono::{DateTime, NaiveDate, Utc};
use futures::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Pull requests on one page of a search, the most GitHub gives.
const PER_PAGE: usize = 100;
/// GitHub gives no more pages of one search.
const PAGES: usize = 10;
/// Histories read at the same time.
const AT_ONCE: usize = 4;
/// Histories read in an hour at most: the bots and whatever else signs in as
/// the person share GitHub's limit of 5,000 requests.
const MOST: usize = 1000;
/// Requests an hour that are left to the others in any case.
const RESERVE: u64 = 2500;
/// Characters of a problem that a warning tells.
const REASON: usize = 200;

pub struct Collector<'a> {
    github: &'a GitHub,
    token: &'a str,
    store: &'a Store,
    /// Whose numbers these are.
    pub login: String,
}

/// What a read leaves besides the pull requests in the store.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Left {
    /// The pull requests that wait for the person's review.
    pub waiting: Vec<String>,
    pub warnings: Vec<String>,
}

impl<'a> Collector<'a> {
    pub async fn new(github: &'a GitHub, token: &'a str, store: &'a Store) -> Result<Self> {
        let (user, _) = github.get::<User>(token, "/user", &[]).await?;
        Ok(Self {
            github,
            token,
            store,
            login: user.login,
        })
    }

    /// Read what changed since `since`: what the person opened, reviewed or
    /// commented on, and what was merged in `repos`, where they may have
    /// merged it.
    pub async fn collect(
        &self,
        repos: &[&str],
        since: NaiveDate,
        on: &(dyn Fn(Progress) + Sync),
    ) -> Result<Left> {
        let own = [
            format!("is:merged author:@me merged:>={since}"),
            format!("reviewed-by:@me -author:@me updated:>={since}"),
            format!("commenter:@me updated:>={since}"),
        ];
        let mut left = Left::default();
        let mut found = BTreeMap::new();
        for search in &own {
            self.search(search, &mut found, &mut left.warnings).await?;
        }
        for repo in repos {
            let merged = format!("is:merged repo:{repo} merged:>={since}");
            let read = self.search(&merged, &mut found, &mut left.warnings).await;
            // A project that is gone does not keep the others from counting.
            left.warnings
                .extend(read.err().map(|e| format!("Cannot search {repo}. {e:#}")));
        }
        let mut waiting = BTreeMap::new();
        let asked = "is:open draft:false archived:false review-requested:@me";
        self.search(asked, &mut waiting, &mut left.warnings).await?;
        left.waiting = waiting.keys().cloned().collect();
        found.extend(waiting);
        self.read(found, on, &mut left.warnings).await?;
        Ok(left)
    }

    async fn search(
        &self,
        filter: &str,
        found: &mut BTreeMap<String, Found>,
        warnings: &mut Vec<String>,
    ) -> Result<()> {
        for page in 1..=PAGES {
            let query = [
                ("q", format!("is:pr {filter}")),
                ("sort", "updated".to_owned()),
                ("per_page", PER_PAGE.to_string()),
                ("page", page.to_string()),
            ];
            let answer = self
                .github
                .get::<Search>(self.token, "/search/issues", &query);
            let (answer, _) = answer.await?;
            let last = answer.items.len() < PER_PAGE;
            let named = answer.items.into_iter();
            found.extend(named.filter_map(|f| Some((reference(&f.html_url)?, f))));
            if last {
                return Ok(());
            }
            let most = PAGES * PER_PAGE;
            if page == PAGES && answer.total_count > most {
                warnings.push(format!(
                    "GitHub gives the newest {most} of {} pull requests for `{filter}`.",
                    answer.total_count
                ));
            }
        }
        Ok(())
    }

    /// Those that changed since they were kept, the newest first.
    fn changed(&self, found: BTreeMap<String, Found>) -> Result<Vec<Found>> {
        let known: HashMap<String, DateTime<Utc>> = self.store.known(&self.login)?;
        let changed = |(name, f): &(String, Found)| known.get(name) != Some(&f.updated_at);
        let mut changed: Vec<_> = found.into_iter().filter(changed).collect();
        changed.sort_by_key(|(_, f)| std::cmp::Reverse(f.updated_at));
        Ok(changed.into_iter().map(|(_, f)| f).collect())
    }

    /// Read the history of those that changed. One that cannot be read is a
    /// warning, but when none can, that is an error.
    async fn read(
        &self,
        found: BTreeMap<String, Found>,
        on: &(dyn Fn(Progress) + Sync),
        warnings: &mut Vec<String>,
    ) -> Result<()> {
        let changed = self.changed(found)?;
        let total = changed.len();
        let mut answers = stream::iter(changed)
            .map(|f| self.keep(f))
            .buffer_unordered(AT_ONCE);
        let (mut done, mut problems) = (0, Vec::new());
        while let Some(answer) = answers.next().await {
            done += 1;
            on(Progress { done, total });
            match answer {
                Err(e) => problems.push(e),
                Ok(left) if done < total && enough(done, left) => {
                    warnings.push(later(total - done));
                    break;
                }
                Ok(_) => {}
            }
        }
        let missing = problems.len();
        let Some(first) = problems.into_iter().next() else {
            return Ok(());
        };
        if missing == total {
            return Err(first);
        }
        let why: String = format!("{first:#}").chars().take(REASON).collect();
        warnings.push(format!("{missing} pull requests could not be read: {why}"));
        Ok(())
    }

    /// Returns how many more requests GitHub takes this hour.
    async fn keep(&self, found: Found) -> Result<Option<u64>> {
        let (history, left) = history(self.github, self.token, &found).await?;
        let Some(pull) = Pull::new(&found, &history, &self.login) else {
            return Ok(left);
        };
        self.store.save(&self.login, &pull, found.updated_at)?;
        Ok(left)
    }
}

/// Whether the rest waits for the next hour, given the requests `left`.
fn enough(done: usize, left: Option<u64>) -> bool {
    done >= MOST || left.is_some_and(|left| left < RESERVE)
}

fn later(count: usize) -> String {
    format!(
        "The history of {count} pull requests is still to be read: Auauah leaves some of \
         GitHub's hourly limit to others and goes on in the next hour."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_leaves_requests_to_others() {
        assert!(!enough(1, Some(RESERVE)));
        assert!(enough(1, Some(RESERVE - 1)));
        assert!(enough(MOST, Some(5_000)));
        assert!(!enough(MOST - 1, None));
    }
}
