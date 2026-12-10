use jiff::{Timestamp, Zoned};

const KIB: f64 = 1024.0;

/// Unit of a [`FormattedSize`]; the display label is supplied by the UI layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeUnit {
    Kb,
    Mb,
    Gb,
    Tb,
}

impl SizeUnit {
    fn next(self) -> Option<Self> {
        match self {
            Self::Kb => Some(Self::Mb),
            Self::Mb => Some(Self::Gb),
            Self::Gb => Some(Self::Tb),
            Self::Tb => None,
        }
    }
}

/// A human-readable size split into a number and a unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormattedSize {
    pub value: f64,
    pub unit: SizeUnit,
    /// Decimals to display: 0 for KB, 1 for larger units.
    pub fraction_digits: usize,
}

impl FormattedSize {
    /// The number rendered with `.` as decimal separator. Localised UIs may
    /// format `value` and `fraction_digits` themselves instead.
    pub fn value_string(&self) -> String {
        format!("{:.*}", self.fraction_digits, self.value)
    }
}

/// Converts a byte count to KB, MB, GB or TB (base 1024).
///
/// Sizes below 1 MB are shown as whole KB (a non-empty file is never `0 KB`);
/// larger sizes carry one decimal.
pub fn format_size(bytes: u64) -> FormattedSize {
    let mut value = bytes as f64 / KIB;
    let mut unit = SizeUnit::Kb;
    while let Some(next) = unit.next() {
        let rounds_up = match unit {
            SizeUnit::Kb => value >= KIB - 0.5,
            _ => value >= KIB - 0.05,
        };
        if !rounds_up {
            break;
        }
        value /= KIB;
        unit = next;
    }
    match unit {
        SizeUnit::Kb => FormattedSize {
            value: if bytes > 0 {
                value.round().max(1.0)
            } else {
                0.0
            },
            unit,
            fraction_digits: 0,
        },
        _ => FormattedSize {
            value,
            unit,
            fraction_digits: 1,
        },
    }
}

/// Calendar-day relation of a moment to "now", for "Today, 19:41" style dates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayRelation {
    Today,
    Yesterday,
    Other,
}

/// Classifies `when` against `now` using the calendar days of `now`'s time zone.
pub fn day_relation(when: Timestamp, now: &Zoned) -> DayRelation {
    let day = when.to_zoned(now.time_zone().clone()).date();
    let today = now.date();
    if day == today {
        DayRelation::Today
    } else if today.yesterday().is_ok_and(|yesterday| day == yesterday) {
        DayRelation::Yesterday
    } else {
        DayRelation::Other
    }
}

/// Estimated time remaining for a transfer, rounded up to whole units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eta {
    Seconds(u64),
    Minutes(u64),
}

/// Estimates the time to move `remaining_bytes` at `bytes_per_second`.
///
/// Under a minute is reported in seconds, otherwise in minutes. Returns `None`
/// when the speed is zero.
pub fn eta(remaining_bytes: u64, bytes_per_second: u64) -> Option<Eta> {
    if bytes_per_second == 0 {
        return None;
    }
    let seconds = remaining_bytes.div_ceil(bytes_per_second);
    Some(if seconds < 60 {
        Eta::Seconds(seconds)
    } else {
        Eta::Minutes(seconds.div_ceil(60))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    fn shown(bytes: u64) -> (String, SizeUnit) {
        let size = format_size(bytes);
        (size.value_string(), size.unit)
    }

    #[test]
    fn sizes_below_one_mb_are_whole_kb() {
        assert_eq!(shown(0), ("0".into(), SizeUnit::Kb));
        assert_eq!(shown(1), ("1".into(), SizeUnit::Kb));
        assert_eq!(shown(1536), ("2".into(), SizeUnit::Kb));
        assert_eq!(shown(512 * 1024), ("512".into(), SizeUnit::Kb));
    }

    #[test]
    fn larger_sizes_have_one_decimal() {
        assert_eq!(shown(MB), ("1.0".into(), SizeUnit::Mb));
        assert_eq!(shown(MB * 3 / 2), ("1.5".into(), SizeUnit::Mb));
        assert_eq!(shown(1024 * MB), ("1.0".into(), SizeUnit::Gb));
        assert_eq!(
            shown(1024 * 1024 * MB * 5 / 2),
            ("2.5".into(), SizeUnit::Tb)
        );
    }

    #[test]
    fn rounding_promotes_to_next_unit() {
        assert_eq!(shown(MB - 1), ("1.0".into(), SizeUnit::Mb));
        assert_eq!(shown(1024 * MB - 1), ("1.0".into(), SizeUnit::Gb));
    }

    fn zoned(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    #[test]
    fn classifies_days() {
        let now = zoned("2026-12-10T19:41:00[Europe/Madrid]");
        let at = |s: &str| zoned(s).timestamp();
        assert_eq!(
            day_relation(at("2026-12-10T00:00:00[Europe/Madrid]"), &now),
            DayRelation::Today
        );
        assert_eq!(
            day_relation(at("2026-12-09T23:59:59[Europe/Madrid]"), &now),
            DayRelation::Yesterday
        );
        assert_eq!(
            day_relation(at("2026-12-08T12:00:00[Europe/Madrid]"), &now),
            DayRelation::Other
        );
        assert_eq!(
            day_relation(at("2026-12-11T01:00:00[Europe/Madrid]"), &now),
            DayRelation::Other
        );
    }

    #[test]
    fn day_boundaries_follow_the_time_zone() {
        let now = zoned("2026-12-10T08:00:00[Asia/Tokyo]");
        let when = zoned("2026-12-09T20:00:00[UTC]").timestamp();
        assert_eq!(day_relation(when, &now), DayRelation::Today);
    }

    #[test]
    fn eta_rounds_up() {
        assert_eq!(eta(100, 0), None);
        assert_eq!(eta(100, 30), Some(Eta::Seconds(4)));
        assert_eq!(eta(59, 1), Some(Eta::Seconds(59)));
        assert_eq!(eta(60, 1), Some(Eta::Minutes(1)));
        assert_eq!(eta(61, 1), Some(Eta::Minutes(2)));
    }
}
