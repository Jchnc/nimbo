use std::collections::BTreeMap;

use crate::error::{Error, Result, parse_toml};

/// Translations flattened into dotted keys such as `sidebar.upload`.
#[derive(Debug, Clone, Default)]
pub struct I18n {
    entries: BTreeMap<String, String>,
}

impl I18n {
    /// Parses and flattens a translation file; `source_name` labels errors.
    pub fn from_toml(source_name: &str, source: &str) -> Result<Self> {
        let table: toml::Table = parse_toml(source_name, source)?;
        let mut entries = BTreeMap::new();
        flatten("", &table, &mut entries)?;
        Ok(Self { entries })
    }

    /// Returns the translation for `key`, or the key itself when missing.
    pub fn t<'a>(&'a self, key: &'a str) -> &'a str {
        self.entries.get(key).map_or(key, String::as_str)
    }

    /// Returns the translation for `key` with `{name}` placeholders replaced.
    pub fn t_with(&self, key: &str, args: &[(&str, &str)]) -> String {
        interpolate(self.t(key), args)
    }

    /// Picks `{key}.one` when `count` is 1 and `{key}.other` otherwise.
    pub fn plural<'a>(&'a self, key: &'a str, count: u64) -> &'a str {
        let form = if count == 1 { "one" } else { "other" };
        self.entries
            .get(&format!("{key}.{form}"))
            .map_or(key, String::as_str)
    }

    /// Like [`I18n::plural`], also filling `{count}` and any extra placeholders.
    pub fn plural_with(&self, key: &str, count: u64, args: &[(&str, &str)]) -> String {
        let number = self.format_count(count);
        let mut all = vec![("count", number.as_str())];
        all.extend_from_slice(args);
        interpolate(self.plural(key, count), &all)
    }

    /// The decimal mark of the language (`number.decimal_separator`).
    pub fn decimal_separator(&self) -> &str {
        self.entries
            .get("number.decimal_separator")
            .map_or(".", String::as_str)
    }

    /// `value` with the language's thousands separator, such as "1.039" or
    /// "1,039". Numbers below 1000 are left as they are.
    pub fn format_count(&self, value: u64) -> String {
        let separator = self
            .entries
            .get("number.thousands_separator")
            .map_or(",", String::as_str);
        let digits = value.to_string();
        let mut out = String::with_capacity(digits.len() + digits.len() / 3 * separator.len());
        for (index, digit) in digits.chars().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(3) {
                out.push_str(separator);
            }
            out.push(digit);
        }
        out
    }

    /// A decimal number with `fraction_digits` decimals and the language's
    /// separators, such as "165,9" or "1,024.5".
    pub fn format_decimal(&self, value: f64, fraction_digits: usize) -> String {
        let text = format!("{:.*}", fraction_digits, value.max(0.));
        let (whole, fraction) = match text.split_once('.') {
            Some((whole, fraction)) => (whole, Some(fraction)),
            None => (text.as_str(), None),
        };
        let whole = whole
            .parse::<u64>()
            .map_or_else(|_| whole.to_owned(), |whole| self.format_count(whole));
        match fraction {
            Some(fraction) => format!("{whole}{}{fraction}", self.decimal_separator()),
            None => whole,
        }
    }

    /// Iterates every flattened key in sorted order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }
}

fn flatten(prefix: &str, table: &toml::Table, out: &mut BTreeMap<String, String>) -> Result<()> {
    for (name, value) in table {
        let key = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}.{name}")
        };
        match value {
            toml::Value::String(text) => {
                out.insert(key, text.clone());
            }
            toml::Value::Table(inner) => flatten(&key, inner, out)?,
            _ => {
                return Err(Error::invalid(
                    key,
                    "translations must be strings or tables",
                ));
            }
        }
    }
    Ok(())
}

/// Replaces `{name}` placeholders in one pass; unknown placeholders stay as written.
fn interpolate(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) => {
                let name = &after[..end];
                match args.iter().find(|(key, _)| *key == name) {
                    Some((_, value)) => out.push_str(value),
                    None => out.push_str(&rest[start..start + end + 2]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::embedded;

    fn sample() -> I18n {
        I18n::from_toml(
            "sample",
            r#"
            greeting = "Hello {name}"
            [items]
            one = "{count} item"
            other = "{count} items"
            "#,
        )
        .unwrap()
    }

    #[test]
    fn looks_up_and_falls_back_to_key() {
        let i18n = sample();
        assert_eq!(i18n.t("greeting"), "Hello {name}");
        assert_eq!(i18n.t("missing.key"), "missing.key");
    }

    #[test]
    fn interpolates_placeholders() {
        let i18n = sample();
        assert_eq!(i18n.t_with("greeting", &[("name", "Ana")]), "Hello Ana");
        assert_eq!(i18n.t_with("greeting", &[]), "Hello {name}");
    }

    #[test]
    fn formats_numbers_with_the_language_separators() {
        let es = embedded::i18n("es").unwrap();
        let en = embedded::i18n("en").unwrap();
        assert_eq!(es.format_count(1_039), "1.039");
        assert_eq!(en.format_count(1_039), "1,039");
        assert_eq!(es.format_count(999), "999");
        assert_eq!(es.format_count(1_234_567), "1.234.567");
        assert_eq!(es.format_decimal(165.894, 2), "165,89");
        assert_eq!(en.format_decimal(165.894, 1), "165.9");
        assert_eq!(en.format_decimal(1234.5, 1), "1,234.5");
        assert_eq!(es.format_decimal(7.0, 0), "7");
        assert_eq!(
            es.plural_with("selection.count", 1_039, &[]),
            "1.039 seleccionados"
        );
    }

    #[test]
    fn chooses_plural_forms() {
        let i18n = sample();
        assert_eq!(i18n.plural_with("items", 1, &[]), "1 item");
        assert_eq!(i18n.plural_with("items", 0, &[]), "0 items");
        assert_eq!(i18n.plural_with("items", 5, &[]), "5 items");
        assert_eq!(i18n.plural("nothing", 2), "nothing");
    }

    #[test]
    fn rejects_non_string_values() {
        assert!(I18n::from_toml("bad", "n = 3").is_err());
    }

    #[test]
    fn languages_define_identical_keys() {
        let sets: Vec<(&str, BTreeSet<String>)> = embedded::languages()
            .map(|id| {
                let i18n = embedded::i18n(id).unwrap();
                (id, i18n.keys().map(str::to_owned).collect())
            })
            .collect();
        let (base_id, base) = &sets[0];
        for (id, keys) in &sets[1..] {
            let missing: Vec<_> = base.difference(keys).collect();
            let extra: Vec<_> = keys.difference(base).collect();
            assert!(
                missing.is_empty() && extra.is_empty(),
                "`{id}` vs `{base_id}`: missing {missing:?}, extra {extra:?}"
            );
        }
    }

    #[test]
    fn theme_and_accent_names_are_translated() {
        let catalog = crate::Catalog::embedded().unwrap();
        for id in embedded::languages() {
            let i18n = embedded::i18n(id).unwrap();
            let keys = catalog
                .themes()
                .iter()
                .map(|t| &t.name_key)
                .chain(catalog.accents().iter().map(|a| &a.name_key));
            for key in keys {
                assert_ne!(i18n.t(key), key, "`{id}` lacks `{key}`");
            }
        }
    }
}
