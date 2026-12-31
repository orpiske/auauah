//! The report about a period: for the page, and as Markdown.

mod markdown;
mod words;

use self::words::{Unit, plural, value};
use super::{
    Counted,
    bots::Insights,
    numbers::{Numbers, Share, Source, Times},
    period::{Hours, Period},
    pulls::Pull,
};
use chrono::Utc;
use serde::Serialize;

/// Entries of each kind under "Worth a look".
const LOOK: usize = 3;

/// What a change of a number means.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Good {
    More,
    Less,
    /// Neither is better.
    Any,
}

/// One metric.
#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub id: &'static str,
    pub label: &'static str,
    pub unit: Unit,
    pub good: Good,
    pub now: Option<f64>,
    /// In the period before.
    pub before: Option<f64>,
    /// The median of the four weeks before.
    pub usual: Option<f64>,
    pub note: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Week {
    pub id: String,
    pub label: String,
    /// The person's own and those of others that they merged.
    pub merged: usize,
    pub reviewed: usize,
    pub touches_per_merge: Option<f64>,
    /// It is not over.
    pub so_far: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Project {
    pub repo: String,
    pub merged_own: usize,
    pub merged_others: usize,
    pub merged_updates: usize,
    pub reviewed: usize,
    pub wait: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BotRow {
    pub name: String,
    pub merged: usize,
    pub unattended: usize,
    pub wait: Option<f64>,
    pub usd: f64,
    pub sessions: usize,
    pub unpriced: usize,
}

/// Something that the person may want to open.
#[derive(Clone, Debug, Serialize)]
pub struct Look {
    pub reference: String,
    pub title: String,
    pub url: String,
    pub why: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    /// Of the week, when it is one.
    pub id: Option<String>,
    pub label: String,
    pub before: String,
    /// The period is not over.
    pub so_far: bool,
    pub login: String,
    pub summary: Vec<String>,
    pub rows: Vec<Row>,
    /// The newest last.
    pub weeks: Vec<Week>,
    pub projects: Vec<Project>,
    pub bots: Vec<BotRow>,
    pub look: Vec<Look>,
    /// What the numbers leave out.
    pub notes: Vec<String>,
}

pub struct Parts<'a> {
    pub source: &'a Source<'a>,
    /// The period, and those before it.
    pub counted: Vec<Counted>,
    /// The newest first.
    pub weeks: Vec<Counted>,
    /// References of the pull requests that wait for the person.
    pub waiting: Vec<String>,
    pub notes: Vec<String>,
}

/// `None` without a period.
pub fn report(parts: Parts<'_>) -> Option<Report> {
    let now = parts.counted.first()?;
    let before = parts.counted.get(1)?;
    let rows = rows(&parts.counted);
    let period = now.period;
    let mut notes = notes(now);
    notes.extend(parts.notes);
    Some(Report {
        id: period.is_week().then(|| period.id()),
        label: period.label(),
        before: before.period.label(),
        so_far: !period.is_over(),
        login: parts.source.login.to_owned(),
        summary: summary(&now.numbers, &before.numbers, period.is_over()),
        rows,
        weeks: parts.weeks.iter().rev().map(week).collect(),
        projects: projects(parts.source, period),
        bots: now.bots.iter().map(bot).collect(),
        look: look(parts.source, now, &parts.waiting),
        notes,
    })
}

type Read = fn(&Numbers) -> Option<f64>;

/// The metrics in the order of the report, the headline first.
const METRICS: [(&str, &str, Unit, Good, Read); 12] = [
    (
        "touches",
        "Touches per merged pull request",
        Unit::Ratio,
        Good::Less,
        Numbers::touches_per_merge,
    ),
    (
        "merged_own",
        "Your pull requests merged",
        Unit::Count,
        Good::More,
        |n| Some(n.merged_own as f64),
    ),
    (
        "merged_others",
        "Merged for others",
        Unit::Count,
        Good::More,
        |n| Some(n.merged_others as f64),
    ),
    (
        "one_round",
        "Merged in one round",
        Unit::Percent,
        Good::More,
        |n| n.one_round.ratio(),
    ),
    (
        "reviewed",
        "Pull requests reviewed",
        Unit::Count,
        Good::Any,
        |n| Some(n.reviewed as f64),
    ),
    (
        "review_wait",
        "Wait for your review",
        Unit::Time,
        Good::Less,
        |n| n.wait.median(),
    ),
    (
        "bot_wait",
        "Bots waiting for you",
        Unit::Time,
        Good::Less,
        |n| n.bots.as_ref()?.waits.median(),
    ),
    (
        "own_time",
        "Time to merge, yours",
        Unit::Time,
        Good::Less,
        |n| n.own.whole.median(),
    ),
    (
        "others_time",
        "Time to merge, others",
        Unit::Time,
        Good::Less,
        |n| n.others.whole.median(),
    ),
    ("rework", "Rework", Unit::Percent, Good::Less, |n| {
        n.rework.ratio()
    }),
    (
        "cost",
        "Bot cost per merged ticket",
        Unit::Usd,
        Good::Less,
        |n| n.bots.as_ref()?.cost_per_merge(),
    ),
    ("ai", "AI-assisted", Unit::Percent, Good::Any, |n| {
        n.ai.ratio()
    }),
];

fn rows(counted: &[Counted]) -> Vec<Row> {
    let (Some(now), rest) = (counted.first(), counted.get(1..).unwrap_or_default()) else {
        return Vec::new();
    };
    let metrics = METRICS.iter();
    let rows = metrics.map(|(id, label, unit, good, read)| Row {
        id,
        label,
        unit: *unit,
        good: *good,
        now: read(&now.numbers),
        before: rest.first().and_then(|c| read(&c.numbers)),
        usual: usual(rest, *read),
        note: note(id, &now.numbers),
    });
    // Without bots there is nothing to say about them.
    rows.filter(|r| r.now.or(r.before).or(r.usual).is_some())
        .collect()
}

/// The median of the periods before; `None` when there is only one.
fn usual(rest: &[Counted], read: Read) -> Option<f64> {
    let mut values: Vec<f64> = rest.iter().filter_map(|c| read(&c.numbers)).collect();
    if values.len() < 2 {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let half = values.len() / 2;
    let upper = *values.get(half)?;
    if values.len() % 2 == 1 {
        return Some(upper);
    }
    Some(f64::midpoint(*values.get(half - 1)?, upper))
}

fn of(share: Share) -> String {
    if share.all == 0 {
        return String::new();
    }
    format!("{} of {}", share.some, share.all)
}

/// What stands behind the number.
fn note(id: &str, n: &Numbers) -> String {
    match id {
        "touches" => {
            let merged = n.merged_own + n.merged_others;
            let touches = plural(n.all_touches(), "touch", "touches");
            format!("{touches}, {merged} merged")
        }
        "merged_others" if n.merged_updates > 0 => {
            let updates = plural(n.merged_updates, "dependency update", "dependency updates");
            format!("and {updates}")
        }
        "reviewed" if n.reviews > 0 => {
            let reviews = plural(n.reviews, "review", "reviews");
            format!("{reviews}, {} written by AI", n.marked)
        }
        "review_wait" => waited(n),
        "own_time" => steps(&n.own),
        "others_time" => steps(&n.others),
        "one_round" => of(n.one_round),
        "rework" => of(n.rework),
        "ai" => of(n.ai),
        "bot_wait" | "cost" => n.bots.as_ref().map_or_else(String::new, |b| match id {
            "bot_wait" => plural(b.waits.len(), "answer", "answers"),
            _ => format!("{} in all, {} merged", dollars(b.cost.usd), b.merged),
        }),
        _ => String::new(),
    }
}

fn dollars(usd: f64) -> String {
    value(Unit::Usd, Some(usd))
}

fn waited(n: &Numbers) -> String {
    let Some(slowest) = n.wait.slowest_tenth() else {
        return String::new();
    };
    let time = |t| value(Unit::Time, Some(t));
    let working = n.working_wait.as_ref().and_then(Times::median);
    let working = working.map(|t| format!("{} in working hours, ", time(t)));
    let working = working.unwrap_or_default();
    format!("{working}slowest tenth over {}", time(slowest))
}

fn steps(times: &super::numbers::ToMerge) -> String {
    let steps = [
        ("first review", &times.review),
        ("further rounds", &times.rounds),
        ("approval to merge", &times.approved),
    ];
    let known = steps.iter().filter_map(|(name, t)| {
        let median = t.median()?;
        Some(format!("{name} {}", value(Unit::Time, Some(median))))
    });
    known.collect::<Vec<_>>().join(", ")
}

/// ", up from 31", by what a reader sees of both numbers.
fn change(unit: Unit, now: Option<f64>, before: Option<f64>) -> String {
    let (Some(now), Some(before)) = (now, before) else {
        return String::new();
    };
    let old = value(unit, Some(before));
    if old == value(unit, Some(now)) {
        return ", as before".into();
    }
    let way = if now > before { "up" } else { "down" };
    format!(", {way} from {old}")
}

/// What happened, in a few sentences. They follow from the numbers alone. A
/// count of a period that is not over is not compared.
fn summary(now: &Numbers, before: &Numbers, is_over: bool) -> Vec<String> {
    let merged = |n: &Numbers| n.merged_own + n.merged_others;
    let old = is_over.then(|| merged(before) as f64);
    if merged(now) + now.reviewed == 0 {
        return vec!["You merged and reviewed nothing in this period.".into()];
    }
    let mut lines = vec![format!(
        "You got {} merged{}: {} of your own and {} for others.",
        plural(merged(now), "pull request", "pull requests"),
        change(Unit::Count, Some(merged(now) as f64), old),
        now.merged_own,
        now.merged_others,
    )];
    if let Some(touches) = now.touches_per_merge() {
        let old = before.touches_per_merge();
        lines.push(format!(
            "Each took {} of your touches{}.",
            value(Unit::Ratio, Some(touches)),
            change(Unit::Ratio, Some(touches), old),
        ));
    }
    if let Some(wait) = now.wait.median() {
        lines.push(format!(
            "You reviewed {}. Half of the first reviews took longer than {}{}.",
            plural(now.reviewed, "pull request", "pull requests"),
            value(Unit::Time, Some(wait)),
            change(Unit::Time, Some(wait), before.wait.median()),
        ));
    }
    lines
}

fn week(counted: &Counted) -> Week {
    let numbers = &counted.numbers;
    Week {
        id: counted.period.id(),
        label: counted.period.label(),
        merged: numbers.merged_own + numbers.merged_others,
        reviewed: numbers.reviewed,
        touches_per_merge: numbers.touches_per_merge(),
        so_far: !counted.period.is_over(),
    }
}

fn projects(source: &Source<'_>, period: Period) -> Vec<Project> {
    let all = source.by_project(period).into_iter();
    let projects = all.map(|(repo, n)| Project {
        repo,
        merged_own: n.merged_own,
        merged_others: n.merged_others,
        merged_updates: n.merged_updates,
        reviewed: n.reviewed,
        wait: n.wait.median(),
    });
    projects.collect()
}

fn bot((name, said): &(String, Insights)) -> BotRow {
    let waits: Times = said.answers_secs.iter().copied().collect();
    BotRow {
        name: name.clone(),
        merged: said.merged,
        unattended: said.unattended,
        wait: waits.median(),
        usd: said.cost.usd,
        sessions: said.cost.sessions,
        unpriced: said.cost.unpriced,
    }
}

impl Look {
    fn at(pull: &Pull, why: String) -> Self {
        Self {
            reference: pull.reference.clone(),
            title: pull.title.clone(),
            url: pull.url.clone(),
            why,
        }
    }
}

fn look(source: &Source<'_>, now: &Counted, waiting: &[String]) -> Vec<Look> {
    let mut look = Vec::new();
    if !now.period.is_over() {
        look.extend(still_waiting(source, waiting));
    }
    look.extend(longest_waits(source, now.period));
    let merged = source.merged(now.period).into_iter();
    let repaired = merged.filter(|p| !p.is_update()).filter_map(|pull| {
        let fix = source.repaired_by(pull)?;
        Some(Look::at(
            pull,
            format!("Repaired by {}: {}.", fix.reference, fix.title),
        ))
    });
    look.extend(repaired.take(LOOK));
    let mut costly: Vec<_> = now.bots.iter().flat_map(|(_, said)| &said.costly).collect();
    costly.sort_by(|a, b| b.usd.total_cmp(&a.usd));
    look.extend(costly.into_iter().take(LOOK).map(|c| Look {
        reference: c.reference.clone(),
        title: c.title.clone(),
        url: c.url.clone(),
        why: format!("It cost {}.", value(Unit::Usd, Some(c.usd))),
    }));
    look
}

/// Those that wait for the person's review now, the longest wait first.
fn still_waiting(source: &Source<'_>, waiting: &[String]) -> Vec<Look> {
    let now = Utc::now();
    let mut open: Vec<_> = source
        .pulls
        .iter()
        .filter(|p| waiting.contains(&p.reference) && !p.is_update())
        .filter_map(|p| {
            // A new request after a review starts a new wait.
            let since = p.asked.last().copied().max(p.ready_before(now))?;
            Some(((now - since).num_seconds(), p))
        })
        .collect();
    open.sort_by_key(|(secs, _)| std::cmp::Reverse(*secs));
    let open = open.into_iter().take(LOOK).map(|(secs, pull)| {
        let time = value(Unit::Time, Some(secs as f64));
        Look::at(pull, format!("It has waited {time} for your review."))
    });
    open.collect()
}

fn longest_waits(source: &Source<'_>, period: Period) -> Vec<Look> {
    let mut first = source.first_reviews(period);
    first.sort_by_key(|(_, since, at)| std::cmp::Reverse(*at - *since));
    let first = first.into_iter().take(LOOK).map(|(pull, since, at)| {
        let time = value(Unit::Time, Some((at - since).num_seconds() as f64));
        let working = source.hours.map(|h: Hours| h.between(since, at) as f64);
        let working = working.map(|t| format!(", {} in working hours", value(Unit::Time, Some(t))));
        let working = working.unwrap_or_default();
        Look::at(
            pull,
            format!("It waited {time} for your first review{working}."),
        )
    });
    first.collect()
}

/// What the numbers of the period leave out.
fn notes(now: &Counted) -> Vec<String> {
    let mut notes = Vec::new();
    if !now.silent.is_empty() {
        let names = now.silent.join(", ");
        notes.push(format!(
            "Not in the numbers of the bots: {names}. Update a bot that is too old to tell."
        ));
    }
    if let Some(bots) = now.numbers.bots.as_ref().filter(|b| b.cost.unpriced > 0) {
        notes.push(format!(
            "{} of {} agent sessions have no price, so the real cost is higher.",
            bots.cost.unpriced, bots.cost.sessions,
        ));
    }
    notes
}
