//! Numbers as a person reads them.

use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Count,
    Ratio,
    /// Of one.
    Percent,
    /// In seconds.
    Time,
    Usd,
}

pub fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// The page writes them the same way (`web/src/lib/metrics.ts`).
pub fn value(unit: Unit, value: Option<f64>) -> String {
    let Some(v) = value else {
        return "–".into();
    };
    match unit {
        Unit::Count => format!("{v:.0}"),
        Unit::Ratio => format!("{v:.1}"),
        Unit::Percent => format!("{:.0}%", v * 100.0),
        Unit::Usd => format!("${v:.2}"),
        Unit::Time if v < 60.0 => "under 1 min".into(),
        Unit::Time if v < 3_570.0 => format!("{:.0} min", v / 60.0),
        Unit::Time if v < 172_800.0 => format!("{:.1} h", v / 3_600.0),
        Unit::Time => format!("{:.1} days", v / 86_400.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_has_the_unit_that_fits() {
        let time = |v: f64| value(Unit::Time, Some(v));
        assert_eq!(
            [time(20.0), time(120.0), time(3_600.0)],
            ["under 1 min", "2 min", "1.0 h"]
        );
        assert_eq!([time(26_280.0), time(432_000.0)], ["7.3 h", "5.0 days"]);
        assert_eq!(value(Unit::Percent, Some(0.8)), "80%");
        assert_eq!(value(Unit::Usd, None), "–");
    }
}
