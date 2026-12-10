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
        let number = count.to_string();
        let mut all = vec![("count", number.as_str())];
        all.extend_from_slice(args);
        interpolate(self.plural(key, count), &all)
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
