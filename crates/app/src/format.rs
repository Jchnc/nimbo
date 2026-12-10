//! Locale-aware text for values the core crate formats neutrally.

use nimbo_config::I18n;
use nimbo_core::{SizeUnit, format_size};

use crate::state::Storage;

const BINARY_BASE: f64 = 1024.0;
const USAGE_DECIMALS: usize = 2;

/// The storage summary, such as "1.24 / 2 TB": usage is expressed in the
/// unit of the total, with insignificant zeros dropped.
pub fn storage_usage(i18n: &I18n, storage: Storage) -> String {
    let total = format_size(storage.total);
    let (exponent, unit_key) = match total.unit {
        SizeUnit::Kb => (1, "units.kilobyte"),
        SizeUnit::Mb => (2, "units.megabyte"),
        SizeUnit::Gb => (3, "units.gigabyte"),
        SizeUnit::Tb => (4, "units.terabyte"),
    };
    let used = storage.used as f64 / BINARY_BASE.powi(exponent);
    let total_text = format!("{} {}", trim_decimals(total.value), i18n.t(unit_key));
    i18n.t_with(
        "sidebar.storage_usage",
        &[("used", &trim_decimals(used)), ("total", &total_text)],
    )
}

fn trim_decimals(value: f64) -> String {
    format!("{value:.USAGE_DECIMALS$}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

#[cfg(test)]
mod tests {
    use nimbo_config::embedded;

    use super::*;

    const TIB: u64 = 1 << 40;

    #[test]
    fn expresses_usage_in_the_unit_of_the_total() {
        let i18n = embedded::i18n("es").unwrap();
        let storage = Storage {
            used: TIB * 124 / 100,
            total: TIB * 2,
        };
        assert_eq!(storage_usage(&i18n, storage), "1.24 / 2 TB");
    }
}
