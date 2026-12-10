use std::fs;
use std::io;
use std::path::Path;

use toml_edit::{DocumentMut, Item, Table, Value};

use crate::catalog::Catalog;
use crate::config::ViewMode;
use crate::error::{Error, Result};

/// Writes `appearance.theme` and `appearance.accent` into the user's config file.
///
/// Everything else in the file, comments included, is preserved. A missing file
/// is created. The write is atomic: a sibling temporary file is renamed over `path`.
pub fn save_appearance(path: &Path, theme_id: &str, accent_id: &str) -> Result<()> {
    Catalog::embedded()?.palette(theme_id, accent_id)?;
    update(path, |doc| {
        let appearance = section(doc, "appearance")?;
        set_string(appearance, "theme", theme_id);
        set_string(appearance, "accent", accent_id);
        Ok(())
    })
}

/// Writes `layout.view_mode` into the user's config file, with the same
/// guarantees as [`save_appearance`].
pub fn save_view_mode(path: &Path, mode: ViewMode) -> Result<()> {
    update(path, |doc| {
        set_string(section(doc, "layout")?, "view_mode", mode.as_str());
        Ok(())
    })
}

/// Reads `path` (a missing file counts as empty), applies `change` to the
/// parsed document and writes it back atomically.
fn update(path: &Path, change: impl FnOnce(&mut DocumentMut) -> Result<()>) -> Result<()> {
    let existing = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(Error::io(path, err)),
    };
    let mut doc: DocumentMut = existing.parse().map_err(|source| Error::Edit {
        path: path.to_path_buf(),
        source,
    })?;
    change(&mut doc)?;
    write_atomic(path, &doc.to_string())
}

/// The table `name` of `doc`, created when missing.
fn section<'a>(doc: &'a mut DocumentMut, name: &str) -> Result<&'a mut Table> {
    doc.entry(name)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| Error::invalid(name, "must be a table"))
}

/// Replaces a string value in place so its surrounding comments survive.
fn set_string(table: &mut Table, key: &str, value: &str) {
    let mut new = Value::from(value);
    if let Some(old) = table.get(key).and_then(Item::as_value) {
        *new.decor_mut() = old.decor().clone();
    }
    table.insert(key, Item::Value(new));
}

pub(crate) fn write_atomic(path: &Path, contents: &str) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|err| Error::io(parent, err))?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = Path::new(&tmp);
    let result = fs::write(tmp, contents).and_then(|()| fs::rename(tmp, path));
    result.map_err(|err| {
        let _ = fs::remove_file(tmp);
        Error::io(path, err)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn preserves_comments_and_other_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "# my settings\n[appearance]\ntheme = \"oscuro\" # keep me\nlanguage = \"en\"\n\n[sync]\n# fast polling\npoll_interval_s = 10\n",
        )
        .unwrap();

        save_appearance(&path, "claro", "ambar").unwrap();

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# my settings"));
        assert!(text.contains("theme = \"claro\" # keep me"));
        assert!(text.contains("# fast polling"));
        let config = Config::load(Some(&text), None).unwrap();
        assert_eq!(config.appearance.theme, "claro");
        assert_eq!(config.appearance.accent, "ambar");
        assert_eq!(config.appearance.language, "en");
        assert_eq!(config.sync.poll_interval_s, 10);
        assert!(!dir.path().join("config.toml.tmp").exists());
    }

    #[test]
    fn creates_missing_file_and_directories() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("config.toml");
        save_appearance(&path, "medianoche", "plata").unwrap();
        let config = Config::load(Some(&fs::read_to_string(&path).unwrap()), None).unwrap();
        assert_eq!(config.appearance.theme, "medianoche");
    }

    #[test]
    fn saves_the_view_mode_next_to_other_layout_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "[layout]
# panel
details_open = false
",
        )
        .unwrap();
        save_view_mode(&path, ViewMode::Grid).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# panel"));
        let config = Config::load(Some(&text), None).unwrap();
        assert_eq!(config.layout.view_mode, ViewMode::Grid);
        assert!(!config.layout.details_open);
    }

    #[test]
    fn rejects_unknown_ids_without_touching_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        assert!(save_appearance(&path, "nope", "celeste").is_err());
        assert!(!path.exists());
    }
}
