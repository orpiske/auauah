//! The days that a report is about, in the time zone of Auauah's machine.

use anyhow::{Context, Result, bail};
use chrono::{
    DateTime, Datelike, Days, Local, Months, NaiveDate, NaiveTime, TimeZone, Utc, Weekday,
};
use serde::{Deserialize, Serialize};

/// Whole days, from the first to the last, both included.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct Period {
    pub first: NaiveDate,
    pub last: NaiveDate,
}

/// What a person asks for: a week, a month or two days. Without any, the
/// caller chooses.
#[derive(Clone, Debug, Default, Deserialize, clap::Args)]
#[serde(default, deny_unknown_fields)]
pub struct Asked {
    /// A week, such as 2026-W52.
    #[arg(long, conflicts_with_all = ["month", "from", "to"])]
    pub week: Option<String>,
    /// A month, such as 2026-12.
    #[arg(long, conflicts_with_all = ["from", "to"])]
    pub month: Option<String>,
    /// The first day, such as 2026-12-01.
    #[arg(long, requires = "to")]
    pub from: Option<NaiveDate>,
    /// The last day.
    #[arg(long, requires = "from")]
    pub to: Option<NaiveDate>,
}

/// The first moment of `day`. A clock change may skip midnight: then the
/// first one after it.
fn start_of(day: NaiveDate) -> DateTime<Utc> {
    let midnight = day.and_time(NaiveTime::MIN);
    let hours = (0..4).map(|h| midnight + chrono::TimeDelta::hours(h));
    let local = hours.filter_map(|t| Local.from_local_datetime(&t).earliest());
    local
        .map(|t| t.to_utc())
        .next()
        .unwrap_or_else(|| midnight.and_utc())
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn add(day: NaiveDate, days: u64) -> NaiveDate {
    day.checked_add_days(Days::new(days)).unwrap_or(day)
}

fn take(day: NaiveDate, days: u64) -> NaiveDate {
    day.checked_sub_days(Days::new(days)).unwrap_or(day)
}

impl Period {
    /// The week, Monday to Sunday, that `day` is in.
    pub fn week_of(day: NaiveDate) -> Self {
        let first = take(day, u64::from(day.weekday().num_days_from_monday()));
        Self {
            first,
            last: add(first, 6),
        }
    }

    fn month_of(first: NaiveDate) -> Self {
        let next = first.checked_add_months(Months::new(1)).unwrap_or(first);
        Self {
            first,
            last: take(next, 1),
        }
    }

    /// The last week that is over.
    pub fn last_week() -> Self {
        Self::week_of(today()).before()
    }

    /// `None` when nothing is asked for.
    pub fn asked(asked: &Asked) -> Result<Option<Self>> {
        if let Some(week) = &asked.week {
            return parse_week(week).map(Some);
        }
        if let Some(month) = &asked.month {
            let first = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d");
            let first = first.context("a month looks like 2026-12")?;
            return Ok(Some(Self::month_of(first)));
        }
        match (asked.from, asked.to) {
            (Some(first), Some(last)) if first <= last => Ok(Some(Self { first, last })),
            (None, None) => Ok(None),
            (Some(_), Some(_)) => bail!("the first day is after the last one"),
            _ => bail!("give both the first and the last day"),
        }
    }

    pub fn start(self) -> DateTime<Utc> {
        start_of(self.first)
    }

    /// The first moment after it.
    pub fn end(self) -> DateTime<Utc> {
        start_of(add(self.last, 1))
    }

    pub fn has(self, at: DateTime<Utc>) -> bool {
        self.start() <= at && at < self.end()
    }

    pub fn is_over(self) -> bool {
        self.last < today()
    }

    pub fn is_week(self) -> bool {
        self == Self::week_of(self.first)
    }

    fn is_month(self) -> bool {
        self.first.day() == 1 && self == Self::month_of(self.first)
    }

    /// The one before it: of a month a month, of others as many days.
    pub fn before(self) -> Self {
        if self.is_month() {
            let first = self.first.checked_sub_months(Months::new(1));
            return Self::month_of(first.unwrap_or(self.first));
        }
        let days = (self.last - self.first).num_days().unsigned_abs() + 1;
        Self {
            first: take(self.first, days),
            last: take(self.first, 1),
        }
    }

    /// `2026-W52` for a week.
    pub fn id(self) -> String {
        self.first.format("%G-W%V").to_string()
    }

    /// "14 to 20 December 2026".
    pub fn label(self) -> String {
        if self.is_month() {
            return self.first.format("%B %Y").to_string();
        }
        let same_month = self.first.month() == self.last.month();
        let same_year = self.first.year() == self.last.year();
        let first = match (same_year, same_month) {
            _ if self.first == self.last => return self.last.format("%-d %B %Y").to_string(),
            (true, true) => "%-d",
            (true, false) => "%-d %B",
            _ => "%-d %B %Y",
        };
        let (first, last) = (self.first.format(first), self.last.format("%-d %B %Y"));
        format!("{first} to {last}")
    }
}

fn parse_week(text: &str) -> Result<Period> {
    let parts = text.split_once("-W");
    let monday = parts.and_then(|(year, week)| {
        NaiveDate::from_isoywd_opt(year.parse().ok()?, week.parse().ok()?, Weekday::Mon)
    });
    Ok(Period::week_of(
        monday.context("a week looks like 2026-W52")?,
    ))
}

/// The hours of a working day, Monday to Friday.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hours {
    pub from: NaiveTime,
    pub to: NaiveTime,
}

impl std::str::FromStr for Hours {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let time = |t: &str| NaiveTime::parse_from_str(t.trim(), "%H:%M").ok();
        let hours = text.split_once('-');
        let hours = hours.and_then(|(from, to)| Some((time(from)?, time(to)?)));
        match hours {
            Some((from, to)) if from < to => Ok(Self { from, to }),
            _ => bail!("working_hours looks like 09:00-17:00, not {text:?}"),
        }
    }
}

impl Hours {
    /// The working seconds between two moments.
    pub fn between(&self, start: DateTime<Utc>, end: DateTime<Utc>) -> i64 {
        let (start, end) = (
            start.with_timezone(&Local).naive_local(),
            end.with_timezone(&Local).naive_local(),
        );
        let days = start.date().iter_days().take_while(|d| *d <= end.date());
        let days = days.filter(|d| !matches!(d.weekday(), Weekday::Sat | Weekday::Sun));
        days.map(|day| {
            let (from, to) = (day.and_time(self.from), day.and_time(self.to));
            (to.min(end) - from.max(start)).num_seconds().max(0)
        })
        .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn period(first: &str, last: &str) -> Period {
        Period {
            first: day(first),
            last: day(last),
        }
    }

    #[test]
    fn a_week_is_monday_to_sunday_across_the_year() {
        let week = Period::week_of(day("2026-12-31"));
        assert_eq!(week, period("2026-12-28", "2027-01-03"));
        assert_eq!(
            (week.id().as_str(), week.label().as_str()),
            ("2026-W53", "28 December 2026 to 3 January 2027")
        );
        assert_eq!(parse_week("2026-W53").unwrap(), week);
        assert_eq!(week.before().label(), "21 to 27 December 2026");
        assert!(week.has(week.start()) && !week.has(week.end()));
    }

    #[test]
    fn reads_what_a_person_asks_for() {
        let asked = |month: Option<&str>, days: Option<(&str, &str)>| {
            Period::asked(&Asked {
                week: None,
                month: month.map(Into::into),
                from: days.map(|(from, _)| day(from)),
                to: days.map(|(_, to)| day(to)),
            })
        };
        assert_eq!(asked(None, None).unwrap(), None);
        let march = asked(Some("2026-03"), None).unwrap().unwrap();
        assert_eq!(march.before(), period("2026-02-01", "2026-02-28"));
        let three = asked(None, Some(("2026-12-08", "2026-12-10"))).unwrap();
        assert_eq!(three.unwrap().before(), period("2026-12-05", "2026-12-07"));
        assert!(asked(None, Some(("2026-12-10", "2026-12-08"))).is_err());
        assert!(asked(Some("December"), None).is_err());
        assert!(parse_week("2026-W54").is_err() && parse_week("52").is_err());
    }

    #[test]
    fn a_night_and_a_weekend_are_not_working_hours() {
        let hours: Hours = "09:00-17:00".parse().unwrap();
        let at = |text: &str| {
            let local = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap();
            Local.from_local_datetime(&local).unwrap().to_utc()
        };
        // From Friday 16:00 to Monday 10:00.
        let waited = hours.between(at("2026-12-11 16:00"), at("2026-12-14 10:00"));
        assert_eq!(waited, 2 * 3600);
        assert_eq!(
            hours.between(at("2026-12-12 09:00"), at("2026-12-12 12:00")),
            0
        );
        assert!("17:00-09:00".parse::<Hours>().is_err());
    }
}
