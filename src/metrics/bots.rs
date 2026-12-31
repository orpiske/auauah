//! What the bots say about a period. Each bot adds up its own tickets.

use super::numbers::Times;
use serde::{Deserialize, Serialize};

/// What one bot answers. Bots run different versions: a missing field is
/// zero, and an unknown one is ignored.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Insights {
    /// Tickets whose pull request was merged.
    pub merged: usize,
    /// Those for which no person had to do anything at the bot.
    pub unattended: usize,
    /// How long the bot waited for each answer that a person gave.
    pub answers_secs: Vec<i64>,
    pub cost: Cost,
    /// The tickets that cost most, the first the most.
    pub costly: Vec<Costly>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Costly {
    pub reference: String,
    pub title: String,
    pub url: String,
    pub usd: f64,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Cost {
    pub usd: f64,
    pub sessions: usize,
    /// Sessions of agents that do not say what they cost.
    pub unpriced: usize,
}

/// The bots together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BotNumbers {
    pub merged: usize,
    pub unattended: usize,
    pub waits: Times,
    pub cost: Cost,
}

impl BotNumbers {
    /// `None` without any bot.
    pub fn sum<'a>(bots: impl Iterator<Item = &'a Insights> + Clone) -> Option<Self> {
        bots.clone().next()?;
        let mut sum = Self {
            waits: bots
                .clone()
                .flat_map(|b| b.answers_secs.iter().copied())
                .collect(),
            ..Self::default()
        };
        for bot in bots {
            sum.merged += bot.merged;
            sum.unattended += bot.unattended;
            sum.cost.usd += bot.cost.usd;
            sum.cost.sessions += bot.cost.sessions;
            sum.cost.unpriced += bot.cost.unpriced;
        }
        Some(sum)
    }

    /// All that was spent, for each merged ticket. `None` when no session has
    /// a price.
    pub fn cost_per_merge(&self) -> Option<f64> {
        let priced = self.cost.sessions > self.cost.unpriced;
        (priced && self.merged > 0).then(|| self.cost.usd / self.merged as f64)
    }
}
