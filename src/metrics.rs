//! The person's own numbers: what got finished, how much of their attention
//! it took, and how long others and the bots waited for them.

mod bots;
mod collect;
mod numbers;
mod period;
mod pulls;
mod report;
mod store;

pub use self::{
    bots::Insights,
    period::{Asked, Hours, Period},
    report::Report,
};

use self::{
    bots::BotNumbers,
    collect::{Collector, Left},
    numbers::{Numbers, Source},
    store::Store,
};
use crate::{fleet::Fleet, github::GitHub, settings::Settings};
use anyhow::Result;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// Between two reads of GitHub.
const INTERVAL: Duration = Duration::from_hours(1);
/// The wait after GitHub could not be read.
const RETRY: Duration = Duration::from_mins(5);
/// Weeks before this one that the page can show.
const WEEKS: usize = 8;
/// Weeks before a week that say what is usual.
const USUAL: usize = 4;

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

/// A read of GitHub that succeeded. The pull requests are in the store.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Read {
    login: String,
    /// The first day that was read.
    since: NaiveDate,
    at: DateTime<Utc>,
    left: Left,
}

#[derive(Debug, Default)]
struct State {
    last: Option<Read>,
    running: Option<Progress>,
    error: Option<String>,
}

#[derive(Debug)]
pub struct Metrics {
    settings: Settings,
    fleet: Arc<Fleet>,
    github: GitHub,
    store: Store,
    state: Mutex<State>,
}

/// The numbers as the page shows them.
#[derive(Debug, Serialize)]
pub struct MetricsView {
    /// `None` until GitHub was read once.
    pub report: Option<Report>,
    /// The weeks to choose from, the newest first.
    pub weeks: Vec<Choice>,
    pub running: Option<Progress>,
    pub read_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Choice {
    pub id: String,
    pub label: String,
}

/// The numbers of a period, and which bots are not in them.
struct Counted {
    period: Period,
    numbers: Numbers,
    bots: Vec<(String, Insights)>,
    silent: Vec<String>,
}

/// `period` and the `count` before it, the newest first.
fn back(period: Period, count: usize) -> Vec<Period> {
    let all = std::iter::successors(Some(period), |p| Some(p.before()));
    all.take(count + 1).collect()
}

impl Metrics {
    /// `None` when the settings turn GitHub off.
    pub fn new(settings: Settings, fleet: Arc<Fleet>) -> Result<Option<Arc<Self>>> {
        if !settings.github.enabled {
            return Ok(None);
        }
        let store = Store::open(settings.database.as_deref())?;
        // After a restart the page has its numbers at once.
        let state = State {
            last: store.last_read()?,
            ..State::default()
        };
        Ok(Some(Arc::new(Self {
            fleet,
            github: GitHub::new(settings.github.clone())?,
            store,
            state: Mutex::new(state),
            settings,
        })))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // No code panics while it holds the lock halfway through a change.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Read GitHub again and again, until the task is dropped.
    pub async fn watch(self: Arc<Self>) {
        loop {
            let oldest = back(Period::week_of(period::today()), WEEKS + USUAL);
            let since = oldest.last().map_or_else(period::today, |p| p.first);
            let read = self.read(since).await;
            tokio::time::sleep(if read.is_ok() { INTERVAL } else { RETRY }).await;
        }
    }

    /// Read what GitHub knows since `since`. What was known stays when it
    /// fails.
    pub async fn read(&self, since: NaiveDate) -> Result<()> {
        self.lock().running = Some(Progress::default());
        let read = self.collect(since).await;
        let mut state = self.lock();
        state.running = None;
        state.error = read.as_ref().err().map(|e| format!("{e:#}"));
        read
    }

    async fn collect(&self, since: NaiveDate) -> Result<()> {
        let token = self.github.token().await?;
        let collector = Collector::new(&self.github, &token, &self.store).await?;
        let repos = self.settings.projects.iter().map(|p| p.repo.as_str());
        let repos: Vec<&str> = repos.collect();
        let on = |progress| self.lock().running = Some(progress);
        let left = Box::pin(collector.collect(&repos, since, &on)).await?;
        let read = Read {
            login: collector.login,
            since,
            at: Utc::now(),
            left,
        };
        self.store.save_read(&read)?;
        self.lock().last = Some(read);
        Ok(())
    }

    /// The first day to read for a report about `period`: it compares.
    pub fn since(period: Period) -> NaiveDate {
        let count = if period.is_week() { WEEKS } else { 1 };
        let oldest = back(period, count);
        let first = oldest.last().map_or(period.first, |p| p.first);
        // The chart has whole weeks.
        let weeks = back(Period::week_of(period.last), WEEKS);
        weeks.last().map_or(first, |w| w.first.min(first))
    }

    pub async fn view(&self, asked: &Asked) -> Result<MetricsView> {
        let this_week = Period::week_of(period::today());
        let period = Period::asked(asked)?.unwrap_or(this_week);
        let report = self.report(period).await?;
        let weeks = back(this_week, WEEKS).into_iter().map(|week| Choice {
            id: week.id(),
            label: week.label(),
        });
        let state = self.lock();
        Ok(MetricsView {
            report,
            weeks: weeks.collect(),
            running: state.running,
            read_at: state.last.as_ref().map(|read| read.at),
            error: state.error.clone(),
        })
    }

    /// The report about `period`; `None` until GitHub was read.
    pub async fn report(&self, period: Period) -> Result<Option<Report>> {
        let Some(read) = self.lock().last.clone() else {
            return Ok(None);
        };
        let mut notes = read.left.warnings;
        notes.extend(too_old(period, read.since));
        let pulls = self.store.pulls(&read.login)?;
        let batches = self.store.batches()?;
        let source = Source {
            login: &read.login,
            pulls: &pulls,
            batches: &batches,
            hours: self.settings.hours()?,
        };
        let count = if period.is_week() { USUAL } else { 1 };
        let counted = self.count_all(&source, back(period, count)).await?;
        let weeks = back(Period::week_of(period.last), WEEKS - 1);
        let weeks = self.count_all(&source, weeks).await?;
        let parts = report::Parts {
            source: &source,
            counted,
            weeks,
            waiting: read.left.waiting,
            notes,
        };
        Ok(report::report(parts))
    }

    async fn count_all(&self, source: &Source<'_>, periods: Vec<Period>) -> Result<Vec<Counted>> {
        let mut counted = Vec::new();
        for period in periods {
            counted.push(self.count(source, period).await?);
        }
        Ok(counted)
    }

    async fn count(&self, source: &Source<'_>, period: Period) -> Result<Counted> {
        let mut bots = self.store.insights(period)?;
        let (asked, silent) = self.fleet.insights(period, &bots).await;
        if period.is_over() {
            for (bot, said) in &asked {
                self.store.save_insights(bot, period, said)?;
            }
        }
        bots.extend(asked);
        bots.sort_by(|(a, _), (b, _)| a.cmp(b));
        let together = BotNumbers::sum(bots.iter().map(|(_, said)| said));
        Ok(Counted {
            period,
            numbers: source.numbers(period, together),
            bots,
            silent,
        })
    }
}

/// What to say when the numbers of `period` cannot be whole.
fn too_old(period: Period, since: NaiveDate) -> Option<String> {
    (period.before().first < since).then(|| {
        let since = since.format("%-d %B %Y");
        format!("GitHub was read from {since} on: what is older is missing.")
    })
}

/// Look for the bots and read GitHub once, for a report on the command line.
pub async fn once(settings: Settings, period: Period) -> Result<Option<Report>> {
    let fleet = Fleet::new(settings.clone())?;
    let Some(metrics) = Metrics::new(settings, Arc::clone(&fleet))? else {
        return Ok(None);
    };
    fleet.refresh().await;
    let since = Metrics::since(period);
    metrics.read(since).await?;
    metrics.report(period).await
}
