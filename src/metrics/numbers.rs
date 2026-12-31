//! The metrics of one period, from the pull requests and the bots.

use super::{
    bots::BotNumbers,
    period::{Hours, Period},
    pulls::Pull,
};
use chrono::{DateTime, TimeDelta, Utc};
use std::collections::{BTreeMap, HashMap, HashSet};

/// What the person does on one pull request within this time is one touch.
const TOUCH: TimeDelta = TimeDelta::minutes(10);
/// Between what a batch did on GitHub and the note about it, at most.
const NOTED: TimeDelta = TimeDelta::minutes(2);
/// How long after a merge a fix of it counts as rework.
const REWORK: TimeDelta = TimeDelta::days(14);

/// What Auauah did on a pull request because the person merged many at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub batch: i64,
    /// When the person asked for the batch.
    pub asked_at: DateTime<Utc>,
    /// A merge, else an approval.
    pub is_merge: bool,
    pub at: DateTime<Utc>,
}

/// What batches did, by pull request.
pub type Batches = HashMap<String, Vec<Done>>;

/// Seconds that things took.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Times(Vec<i64>);

impl FromIterator<i64> for Times {
    fn from_iter<I: IntoIterator<Item = i64>>(times: I) -> Self {
        let mut times: Vec<i64> = times.into_iter().collect();
        times.sort_unstable();
        Self(times)
    }
}

impl Times {
    pub fn median(&self) -> Option<f64> {
        let half = self.0.len() / 2;
        let upper = *self.0.get(half)? as f64;
        if self.0.len() % 2 == 1 {
            return Some(upper);
        }
        Some(f64::midpoint(*self.0.get(half - 1)? as f64, upper))
    }

    /// Nine of ten took no longer.
    pub fn slowest_tenth(&self) -> Option<f64> {
        let place = (self.0.len() * 9).div_ceil(10);
        Some(*self.0.get(place.checked_sub(1)?)? as f64)
    }

    pub const fn len(&self) -> usize {
        self.0.len()
    }
}

/// So many of all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Share {
    pub some: usize,
    pub all: usize,
}

impl Share {
    fn of<'a>(pulls: &[&'a Pull], test: impl Fn(&'a Pull) -> bool) -> Self {
        Self {
            some: pulls.iter().filter(|p| test(p)).count(),
            all: pulls.len(),
        }
    }

    pub fn ratio(self) -> Option<f64> {
        (self.all > 0).then(|| self.some as f64 / self.all as f64)
    }
}

/// How long the steps to a merge took.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToMerge {
    pub whole: Times,
    /// Until the first review.
    pub review: Times,
    /// From there to the last approval.
    pub rounds: Times,
    /// From there to the merge.
    pub approved: Times,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Numbers {
    /// Pull requests of others that the person reviewed.
    pub reviewed: usize,
    /// The reviews on them, and those that say that an AI wrote them.
    pub reviews: usize,
    pub marked: usize,
    pub wait: Times,
    /// The same waits, in working hours only.
    pub working_wait: Option<Times>,
    pub merged_own: usize,
    pub merged_others: usize,
    pub merged_updates: usize,
    pub own: ToMerge,
    pub others: ToMerge,
    /// On GitHub, without what says that an AI did it.
    pub touches: usize,
    pub one_round: Share,
    pub ai: Share,
    pub rework: Share,
    /// `None` when no bot could tell.
    pub bots: Option<BotNumbers>,
}

/// A pull request, since when it waited for the person, and when they reviewed
/// it first.
pub type First<'a> = (&'a Pull, DateTime<Utc>, DateTime<Utc>);

/// All that the metrics are made from.
pub struct Source<'a> {
    pub login: &'a str,
    pub pulls: &'a [Pull],
    pub hours: Option<Hours>,
    pub batches: &'a Batches,
}

impl Numbers {
    /// What the person had to do for each merged pull request. The merges
    /// that only update dependencies are not in it.
    pub fn touches_per_merge(&self) -> Option<f64> {
        let merged = self.merged_own + self.merged_others;
        (merged > 0).then(|| self.all_touches() as f64 / merged as f64)
    }

    /// Those on GitHub, and the answers to bots.
    pub fn all_touches(&self) -> usize {
        self.touches + self.bots.as_ref().map_or(0, |b| b.waits.len())
    }
}

impl<'a> Source<'a> {
    fn is_own(&self, pull: &Pull) -> bool {
        pull.author == self.login
    }

    /// Merged in the period: the person's own, whoever merged them, and
    /// those of others that the person merged.
    pub fn merged(&self, period: Period) -> Vec<&'a Pull> {
        let merged = self.pulls.iter().filter(|p| {
            let own = self.is_own(p) || p.merged_by.as_deref() == Some(self.login);
            own && p.merged_at.is_some_and(|at| period.has(at))
        });
        merged.collect()
    }

    /// The person's first review of a pull request, and how long it waited.
    pub fn first_review(&self, pull: &Pull) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
        if self.is_own(pull) || pull.is_update() {
            return None;
        }
        let at = pull.reviews_by(self.login).map(|r| r.at).min()?;
        let ready = pull.ready_before(at)?;
        let asked = pull.asked.iter().find(|t| **t <= at);
        Some((asked.map_or(ready, |t| ready.max(*t)), at))
    }

    /// The pull requests whose first review was in the period.
    pub fn first_reviews(&self, period: Period) -> Vec<First<'a>> {
        let first = self.pulls.iter().filter_map(|p| {
            let (since, at) = self.first_review(p)?;
            period.has(at).then_some((p, since, at))
        });
        first.collect()
    }

    /// Whether a later one repairs or reverts `pull`.
    pub fn repaired_by(&self, pull: &Pull) -> Option<&'a Pull> {
        let (at, number) = (pull.merged_at?, pull.number()?);
        self.pulls.iter().find(|p| {
            let title = p.title.to_lowercase();
            let repairs = title.starts_with("fix") || title.starts_with("revert");
            let soon = p.merged_at.is_some_and(|t| t > at && t - at <= REWORK);
            repairs && soon && p.repo() == pull.repo() && p.names.contains(&number)
        })
    }

    /// How often the person turned to something in the period. A batch counts
    /// once, however many it merged, when the person asked for it.
    fn touches(&self, period: Period) -> usize {
        let mut clicked = HashSet::new();
        let mut count = 0;
        for pull in self.pulls.iter().filter(|p| !p.is_update()) {
            let mut last: Option<DateTime<Utc>> = None;
            for (at, is_merge) in self.acts(pull) {
                if let Some(done) = self.in_batch(pull, at, is_merge) {
                    if period.has(done.asked_at) {
                        clicked.insert(done.batch);
                    }
                } else if period.has(at) {
                    count += usize::from(last.is_none_or(|last| at - last > TOUCH));
                    last = Some(at);
                }
            }
        }
        count + clicked.len()
    }

    /// When the person did something on `pull`, and whether that merged it.
    fn acts(&self, pull: &Pull) -> Vec<(DateTime<Utc>, bool)> {
        let reviews = pull.reviews_by(self.login).filter(|r| !r.marked);
        let merge = pull
            .merged_at
            .filter(|_| pull.merged_by.as_deref() == Some(self.login));
        let all = reviews.map(|r| r.at).chain(pull.comments.iter().copied());
        let mut all: Vec<_> = all
            .map(|at| (at, false))
            .chain(merge.map(|at| (at, true)))
            .collect();
        all.sort_unstable();
        all
    }

    /// The batch that did what happened on `pull` at `at`, if one did.
    fn in_batch(&self, pull: &Pull, at: DateTime<Utc>, is_merge: bool) -> Option<&'a Done> {
        let done = self.batches.get(&pull.reference)?.iter();
        // Auauah notes it when GitHub has answered.
        let mut same = done.filter(|d| d.is_merge == is_merge && (d.at - at).abs() <= NOTED);
        same.next()
    }

    pub fn numbers(&self, period: Period, bots: Option<BotNumbers>) -> Numbers {
        let (updates, merged): (Vec<_>, Vec<_>) =
            self.merged(period).into_iter().partition(|p| p.is_update());
        let (own, others): (Vec<_>, Vec<_>) = merged.iter().partition(|p| self.is_own(p));
        let refused = |p: &Pull| p.reviews.iter().any(|r| r.state == "changes_requested");
        let mut numbers = Numbers {
            merged_own: own.len(),
            merged_others: others.len(),
            merged_updates: updates.len(),
            own: to_merge(&own),
            others: to_merge(&others),
            touches: self.touches(period),
            one_round: Share::of(&own, |p| !refused(p)),
            ai: Share::of(&merged, |p| p.ai),
            rework: Share::of(&merged, |p| self.repaired_by(p).is_some()),
            bots,
            ..Numbers::default()
        };
        self.add_reviews(&mut numbers, period);
        numbers
    }

    fn add_reviews(&self, numbers: &mut Numbers, period: Period) {
        let first = self.first_reviews(period);
        let waits = first.iter().map(|(_, since, at)| *at - *since);
        numbers.wait = waits.map(|t| t.num_seconds()).collect();
        numbers.working_wait = self.hours.map(|hours| {
            let waits = first
                .iter()
                .map(|(_, since, at)| hours.between(*since, *at));
            waits.collect()
        });
        for pull in self.pulls.iter().filter(|p| !p.is_update()) {
            let given = pull.reviews_by(self.login).filter(|r| period.has(r.at));
            let marked: Vec<bool> = given.map(|r| r.marked).collect();
            numbers.reviewed += usize::from(!marked.is_empty());
            numbers.reviews += marked.len();
            numbers.marked += marked.iter().filter(|m| **m).count();
        }
    }

    /// The numbers of each project that has any, the most merges first.
    pub fn by_project(&self, period: Period) -> Vec<(String, Numbers)> {
        let mut projects: BTreeMap<&str, Vec<Pull>> = BTreeMap::new();
        for pull in self.pulls {
            projects.entry(pull.repo()).or_default().push(pull.clone());
        }
        let numbers = projects.into_iter().map(|(repo, pulls)| {
            let source = Source {
                pulls: &pulls,
                ..*self
            };
            (repo.to_owned(), source.numbers(period, None))
        });
        let mut found: Vec<_> = numbers
            .filter(|(_, n)| n.reviewed + n.merged_own + n.merged_others + n.merged_updates > 0)
            .collect();
        found.sort_by_key(|(_, n)| std::cmp::Reverse(n.merged_own + n.merged_others));
        found
    }
}

fn to_merge(pulls: &[&Pull]) -> ToMerge {
    let mut steps: [Vec<i64>; 4] = Default::default();
    let [whole, review, rounds, approved] = &mut steps;
    for pull in pulls {
        let Some((merged, ready)) = pull
            .merged_at
            .and_then(|at| Some((at, pull.ready_before(at)?)))
        else {
            continue;
        };
        whole.push((merged - ready).num_seconds());
        let before = || pull.reviews.iter().filter(|r| r.at <= merged);
        // A review of the draft did not make anyone wait.
        let Some(first) = before().map(|r| r.at.max(ready)).min() else {
            continue;
        };
        review.push((first - ready).num_seconds());
        let approval = before()
            .filter(|r| r.state == "approved")
            .map(|r| r.at.max(ready));
        if let Some(approval) = approval.max() {
            rounds.push((approval - first).num_seconds());
            approved.push((merged - approval).num_seconds());
        }
    }
    let [whole, review, rounds, approved] = steps.map(Times::from_iter);
    ToMerge {
        whole,
        review,
        rounds,
        approved,
    }
}

#[cfg(test)]
mod tests {
    use super::super::pulls::Review;
    use super::*;

    /// Minutes after noon of Wednesday, 9 December 2026.
    fn at(minutes: i64) -> DateTime<Utc> {
        "2026-12-09T12:00:00Z".parse::<DateTime<Utc>>().unwrap() + TimeDelta::minutes(minutes)
    }

    fn week() -> Period {
        Period::week_of(at(0).date_naive())
    }

    fn pull(number: u64, author: &str) -> Pull {
        Pull {
            reference: format!("o/a#{number}"),
            author: author.into(),
            ready: vec![at(0)],
            ..Pull::default()
        }
    }

    fn review(minutes: i64, by: &str, state: &str, marked: bool) -> Review {
        Review {
            at: at(minutes),
            by: by.into(),
            state: state.into(),
            marked,
        }
    }

    fn merged(mut pull: Pull, minutes: i64, by: &str) -> Pull {
        pull.merged_at = Some(at(minutes));
        pull.merged_by = Some(by.into());
        pull
    }

    fn numbers(pulls: &[Pull]) -> Numbers {
        with_batches(pulls, &Batches::new())
    }

    fn with_batches(pulls: &[Pull], batches: &Batches) -> Numbers {
        let source = Source {
            login: "me",
            pulls,
            hours: None,
            batches,
        };
        source.numbers(week(), None)
    }

    /// Approved and merged by a batch at `minutes`.
    fn by_batch(number: u64, by: &str, minutes: i64) -> Pull {
        let mut pull = merged(pull(number, by), minutes + 1, "me");
        pull.reviews = vec![review(minutes, "me", "approved", false)];
        pull
    }

    /// The batch that did it, which the person asked for at `asked`.
    fn batch(pulls: &[Pull], asked: i64) -> Batches {
        let done = |at, is_merge| Done {
            batch: 1,
            asked_at: self::at(asked),
            is_merge,
            at,
        };
        let each = pulls.iter().map(|p| {
            let all = vec![
                done(p.reviews[0].at, false),
                done(p.merged_at.unwrap(), true),
            ];
            (p.reference.clone(), all)
        });
        each.collect()
    }

    #[test]
    fn a_batch_is_one_touch() {
        let mut pulls = [by_batch(1, "ann", 1), by_batch(2, "bob", 40)];
        assert_eq!(numbers(&pulls).touches, 2);
        let together = batch(&pulls, 0);
        assert_eq!(with_batches(&pulls, &together).touches, 1);
        // It counts when the person asked for it.
        let before = batch(&pulls, -7 * 24 * 60);
        assert_eq!(with_batches(&pulls, &before).touches, 0);
        // What the person did there by hand counts as before.
        pulls[1].comments = vec![at(20)];
        assert_eq!(with_batches(&pulls, &together).touches, 2);
        // Updates make no touches, in a batch or not.
        let updates = [by_batch(3, "dependabot[bot]", 1)];
        assert_eq!(with_batches(&updates, &batch(&updates, 0)).touches, 0);
    }

    #[test]
    fn a_median_is_the_middle_and_the_slowest_tenth_is_an_answer() {
        let times = |n: i64| (1..=n).collect::<Times>();
        assert_eq!(times(0).median(), None);
        assert_eq!(times(0).slowest_tenth(), None);
        assert_eq!(
            (times(3).median(), times(4).median()),
            (Some(2.0), Some(2.5))
        );
        assert_eq!(
            (times(1).slowest_tenth(), times(20).slowest_tenth()),
            (Some(1.0), Some(18.0))
        );
    }

    #[test]
    fn a_wait_starts_when_it_is_ready_and_the_person_was_asked() {
        let mut asked_late = pull(1, "ann");
        asked_late.ready = vec![at(0), at(10)];
        asked_late.asked = vec![at(30), at(100)];
        asked_late.reviews = vec![
            review(90, "me", "commented", true),
            review(200, "me", "approved", false),
        ];
        let mut draft = pull(2, "bob");
        draft.ready = vec![at(0), at(50)];
        draft.reviews = vec![review(60, "me", "approved", false)];
        let own = pull(3, "me");
        let n = numbers(&[asked_late, draft, own]);
        assert_eq!(n.wait, [60 * 60, 10 * 60].into_iter().collect());
        assert_eq!((n.reviewed, n.reviews, n.marked), (2, 3, 1));
    }

    #[test]
    fn what_happens_together_is_one_touch_and_an_ai_makes_none() {
        let mut other = pull(1, "ann");
        other.reviews = vec![
            review(20, "me", "changes_requested", true),
            review(60, "me", "approved", false),
        ];
        other.comments = vec![at(55), at(300)];
        let mut updates = merged(pull(2, "dependabot[bot]"), 5, "me");
        updates.reviews = vec![review(1, "me", "approved", false)];
        let own = merged(pull(3, "me"), 40, "bob");
        let n = numbers(&[merged(other, 61, "me"), updates, own]);
        // At 55 to 61 minutes, and at 300. The merge of the own one was bob's.
        assert_eq!(n.touches, 2);
        assert_eq!((n.merged_own, n.merged_others, n.merged_updates), (1, 1, 1));
        assert_eq!(n.touches_per_merge(), Some(1.0));
    }

    #[test]
    fn the_time_to_a_merge_has_three_steps() {
        let mut own = pull(1, "me");
        own.reviews = vec![
            review(30, "ann", "changes_requested", false),
            review(90, "ann", "approved", false),
        ];
        let n = numbers(&[merged(own, 100, "me"), merged(pull(2, "me"), 20, "me")]);
        let minutes = |times: &Times| times.median().map(|t| t / 60.0);
        assert_eq!(n.own.whole.len(), 2);
        assert_eq!(minutes(&n.own.review), Some(30.0));
        assert_eq!(minutes(&n.own.rounds), Some(60.0));
        assert_eq!(minutes(&n.own.approved), Some(10.0));
        assert_eq!(n.one_round, Share { some: 1, all: 2 });
    }

    #[test]
    fn a_fix_that_names_it_soon_after_is_rework() {
        let fix = |number, title: &str, days: i64| {
            let mut fix = merged(pull(number, "ann"), days * 24 * 60, "ann");
            fix.title = title.into();
            fix.names = vec![1];
            fix
        };
        let of = |later: Pull| {
            numbers(&[merged(pull(1, "me"), 1, "me"), later])
                .rework
                .some
        };
        assert_eq!(of(fix(2, "fix: the first one", 2)), 1);
        assert_eq!(of(fix(2, "Revert \"it\"", 13)), 1);
        assert_eq!(of(fix(2, "feat: more", 2)), 0);
        assert_eq!(of(fix(2, "fix: the first one", 20)), 0);
    }
}
