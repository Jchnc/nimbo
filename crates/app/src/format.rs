//! Locale-aware text for values the core crate formats neutrally: sizes,
//! dates, file types and the storage summary.

use jiff::{Timestamp, Zoned};
use nimbo_config::I18n;
use nimbo_core::{DayRelation, FileEntry, FileKind, SizeUnit, day_relation, format_size};

use crate::state::Storage;

const BINARY_BASE: f64 = 1024.0;
const USAGE_DECIMALS: usize = 2;
const MONTH_KEYS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
/// Label `nimbo_core::extension_label` falls back to for unknown files.
const GENERIC_LABEL: &str = "FILE";
/// Drive-native MIME types and the translation of their type column.
const NATIVE_KINDS: [(&str, &str); 6] = [
    (
        "application/vnd.google-apps.document",
        "kinds.google_document",
    ),
    (
        "application/vnd.google-apps.spreadsheet",
        "kinds.google_spreadsheet",
    ),
    (
        "application/vnd.google-apps.presentation",
        "kinds.google_presentation",
    ),
    (
        "application/vnd.google-apps.drawing",
        "kinds.google_drawing",
    ),
    ("application/vnd.google-apps.form", "kinds.google_form"),
    ("application/vnd.google-apps.shortcut", "kinds.shortcut"),
];

fn unit_key(unit: SizeUnit) -> &'static str {
    match unit {
        SizeUnit::Kb => "units.kilobyte",
        SizeUnit::Mb => "units.megabyte",
        SizeUnit::Gb => "units.gigabyte",
        SizeUnit::Tb => "units.terabyte",
    }
}

/// A byte count with its unit, such as "2.4 GB" or "12 KB".
pub fn bytes_label(i18n: &I18n, bytes: u64) -> String {
    let size = format_size(bytes);
    format!("{} {}", size.value_string(), i18n.t(unit_key(size.unit)))
}

/// The size column: the size of a file, a dash for folders and for files
/// without a stored size (Google-native documents).
pub fn size_column(i18n: &I18n, entry: &FileEntry) -> String {
    match entry.size {
        Some(bytes) if !entry.is_folder() => bytes_label(i18n, bytes),
        _ => i18n.t("common.none").to_owned(),
    }
}

/// The modified column: "Today, 19:41", "Yesterday, 21:15" or "5 Dec 2026".
pub fn modified_label(i18n: &I18n, when: Timestamp, now: &Zoned) -> String {
    let local = when.to_zoned(now.time_zone().clone());
    let time = local.strftime("%H:%M").to_string();
    match day_relation(when, now) {
        DayRelation::Today => i18n.t_with("date.today", &[("time", &time)]),
        DayRelation::Yesterday => i18n.t_with("date.yesterday", &[("time", &time)]),
        DayRelation::Other => {
            let date = local.date();
            let month_key = usize::try_from(date.month() - 1)
                .ok()
                .and_then(|index| MONTH_KEYS.get(index))
                .map_or("", |key| *key);
            i18n.t_with(
                "date.full",
                &[
                    ("day", &date.day().to_string()),
                    ("month", i18n.t(&format!("date.months.{month_key}"))),
                    ("year", &date.year().to_string()),
                ],
            )
        }
    }
}

/// The type column: "Folder", "Video MP4", "Google Document"...
pub fn type_label(i18n: &I18n, entry: &FileEntry) -> String {
    if entry.is_folder() {
        return i18n.t("types.folder").to_owned();
    }
    if let Some((_, key)) = NATIVE_KINDS
        .iter()
        .find(|(mime, _)| *mime == entry.mime_type)
    {
        return i18n.t(key).to_owned();
    }
    let kind_key = match entry.kind {
        FileKind::Folder => "types.folder",
        FileKind::Archive => "kinds.archive",
        FileKind::Video => "kinds.video",
        FileKind::Audio => "kinds.audio",
        FileKind::Image => "kinds.image",
        FileKind::Doc => "kinds.document",
        FileKind::Other => "types.file",
    };
    let kind = i18n.t(kind_key);
    let extension = entry.extension_label();
    if extension == GENERIC_LABEL {
        return kind.to_owned();
    }
    i18n.t_with(
        "types.with_extension",
        &[("kind", kind), ("extension", &extension)],
    )
}

/// The storage summary of the sidebar. With a limit it reads "1.24 / 2 TB",
/// the usage expressed in the unit of the limit with insignificant zeros
/// dropped; without one (unlimited plans) only the usage is shown.
pub fn storage_usage(i18n: &I18n, storage: Storage) -> String {
    let Some(limit) = storage.total else {
        let used = format_size(storage.used);
        let text = format!(
            "{} {}",
            trim_decimals(used.value),
            i18n.t(unit_key(used.unit))
        );
        return i18n.t_with("sidebar.storage_used", &[("used", &text)]);
    };
    let total = format_size(limit);
    let exponent = match total.unit {
        SizeUnit::Kb => 1,
        SizeUnit::Mb => 2,
        SizeUnit::Gb => 3,
        SizeUnit::Tb => 4,
    };
    let used = storage.used as f64 / BINARY_BASE.powi(exponent);
    let total_text = format!(
        "{} {}",
        trim_decimals(total.value),
        i18n.t(unit_key(total.unit))
    );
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
    use nimbo_core::FOLDER_MIME;

    use super::*;

    const TIB: u64 = 1 << 40;
    const MB: u64 = 1 << 20;

    fn es() -> I18n {
        embedded::i18n("es").unwrap()
    }

    fn en() -> I18n {
        embedded::i18n("en").unwrap()
    }

    fn now() -> Zoned {
        "2026-12-10T19:41:00[Europe/Madrid]".parse().unwrap()
    }

    fn at(text: &str) -> Timestamp {
        text.parse::<Zoned>().unwrap().timestamp()
    }

    #[test]
    fn expresses_usage_in_the_unit_of_the_total() {
        let storage = Storage {
            used: TIB * 124 / 100,
            total: Some(TIB * 2),
        };
        assert_eq!(storage_usage(&es(), storage), "1.24 / 2 TB");
    }

    #[test]
    fn unlimited_storage_shows_only_the_usage() {
        let storage = Storage {
            used: TIB * 3 / 2,
            total: None,
        };
        assert_eq!(storage_usage(&es(), storage), "1.5 TB usados");
        assert_eq!(storage_usage(&en(), storage), "1.5 TB used");
    }

    #[test]
    fn sizes_have_units() {
        assert_eq!(bytes_label(&es(), 12 * 1024), "12 KB");
        assert_eq!(bytes_label(&es(), MB * 3 / 2), "1.5 MB");
        assert_eq!(bytes_label(&es(), 4200 * MB), "4.1 GB");
    }

    #[test]
    fn size_column_dashes_folders_and_sizeless_files() {
        let mut folder = FileEntry::new("1", "Dir", FOLDER_MIME);
        folder.size = Some(5);
        assert_eq!(size_column(&es(), &folder), "—");
        let doc = FileEntry::new("2", "Doc", "application/vnd.google-apps.document");
        assert_eq!(size_column(&es(), &doc), "—");
        let mut file = FileEntry::new("3", "a.zip", "application/zip");
        file.size = Some(2 * MB);
        assert_eq!(size_column(&es(), &file), "2.0 MB");
    }

    #[test]
    fn dates_are_relative_to_today() {
        let now = now();
        let label = |when: &str| modified_label(&es(), at(when), &now);
        assert_eq!(label("2026-12-10T19:41:00[Europe/Madrid]"), "Hoy, 19:41");
        assert_eq!(label("2026-12-09T21:15:00[Europe/Madrid]"), "Ayer, 21:15");
        assert_eq!(label("2026-12-05T08:00:00[Europe/Madrid]"), "5 dic 2026");
        assert_eq!(label("2025-01-31T08:00:00[Europe/Madrid]"), "31 ene 2025");
    }

    #[test]
    fn dates_follow_the_language() {
        let label = modified_label(&en(), at("2026-12-05T08:00:00[Europe/Madrid]"), &now());
        assert_eq!(label, "Dec 5, 2026");
        let today = modified_label(&en(), at("2026-12-10T07:05:00[Europe/Madrid]"), &now());
        assert_eq!(today, "Today, 07:05");
    }

    #[test]
    fn types_combine_class_and_extension() {
        let label = |name: &str, mime: &str| type_label(&es(), &FileEntry::new("1", name, mime));
        assert_eq!(label("Juegos", FOLDER_MIME), "Carpeta");
        assert_eq!(label("clip.mp4", "video/mp4"), "Video MP4");
        assert_eq!(label("build.zip", "application/zip"), "Comprimido ZIP");
        assert_eq!(label("GDD.pdf", "application/pdf"), "Documento PDF");
        assert_eq!(label("tune.flac", "audio/flac"), "Audio FLAC");
        assert_eq!(label("pic.png", "image/png"), "Imagen PNG");
        assert_eq!(
            label("setup.exe", "application/octet-stream"),
            "Archivo EXE"
        );
        assert_eq!(label("README", "application/octet-stream"), "Archivo");
        assert_eq!(
            label("Plan", "application/vnd.google-apps.spreadsheet"),
            "Hoja de cálculo de Google"
        );
    }
}
