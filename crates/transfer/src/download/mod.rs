//! Downloads: ranged transfers of regular files and exports of Google-native
//! ones.

mod export;
mod ranged;

pub(crate) use export::{is_native, target_for};

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use nimbo_config::Export;
use nimbo_core::FOLDER_MIME;
use tracing::warn;

use crate::error::TransferError;
use crate::job::{Job, Outcome};
use crate::store::{TransferKind, TransferRecord};

/// Suffix of the temporary file a download is written to.
const PART_SUFFIX: &str = ".part";

/// Runs a download until it finishes or is paused.
pub(crate) async fn run(job: &Job) -> Result<Outcome, TransferError> {
    let record = job.record()?;
    let id = record
        .remote_file_id
        .ok_or_else(|| TransferError::Protocol("download without a source file".to_owned()))?;
    let meta = job.client.file_get(&id).await?;
    if meta.mime_type == FOLDER_MIME {
        return Err(TransferError::Unsupported(
            "folders cannot be downloaded".to_owned(),
        ));
    }
    if let Some(parent) = record.local_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|source| TransferError::io(parent, source))?;
    }
    if export::is_native(&meta.mime_type) {
        export::run(job, &meta).await
    } else {
        ranged::run(job, meta).await
    }
}

/// The temporary file `destination` is written to before the final rename.
pub(crate) fn part_path(destination: &Path) -> PathBuf {
    let mut name = destination.file_name().unwrap_or_default().to_os_string();
    name.push(PART_SUFFIX);
    destination.with_file_name(name)
}

/// Deletes the partial file of a download; other kinds are left alone.
pub(crate) async fn discard_partial(record: &TransferRecord) {
    if record.kind != TransferKind::Download {
        return;
    }
    let part = part_path(&record.local_path);
    if let Err(error) = tokio::fs::remove_file(&part).await
        && error.kind() != ErrorKind::NotFound
    {
        warn!(path = %part.display(), %error, "could not delete a partial download");
    }
}

/// The local file name for a Drive file: made safe for the file system, with
/// the export extension added for Google-native files.
pub(crate) fn local_name(
    name: &str,
    mime_type: &str,
    export: &Export,
) -> Result<String, TransferError> {
    let mut name = sanitize(name);
    if export::is_native(mime_type) {
        let extension = export::target_for(mime_type, export)?.extension;
        let suffix = format!(".{extension}");
        if !name.to_lowercase().ends_with(&suffix) {
            name.push_str(&suffix);
        }
    }
    Ok(name)
}

/// `name` for `attempt == 0`, otherwise `stem (attempt).ext`.
pub(crate) fn numbered_name(name: &str, attempt: u32) -> String {
    if attempt == 0 {
        return name.to_owned();
    }
    let path = Path::new(name);
    match (path.file_stem(), path.extension()) {
        (Some(stem), Some(extension)) => format!(
            "{} ({attempt}).{}",
            stem.to_string_lossy(),
            extension.to_string_lossy()
        ),
        _ => format!("{name} ({attempt})"),
    }
}

/// Replaces characters that no mainstream file system accepts in a name, and
/// anything that could climb out of the destination directory.
fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        "download".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export() -> Export {
        Export {
            document: "docx".to_owned(),
            spreadsheet: "xlsx".to_owned(),
            presentation: "pptx".to_owned(),
            drawing: "png".to_owned(),
        }
    }

    #[test]
    fn part_file_sits_next_to_the_destination() {
        assert_eq!(
            part_path(Path::new("/d/video.mkv")),
            PathBuf::from("/d/video.mkv.part")
        );
    }

    #[test]
    fn names_are_sanitized() {
        assert_eq!(sanitize("a/b:c?.txt"), "a_b_c_.txt");
        assert_eq!(sanitize(".."), "download");
        assert_eq!(sanitize("  report. "), "report");
    }

    #[test]
    fn native_files_get_the_export_extension() {
        let doc = "application/vnd.google-apps.document";
        assert_eq!(local_name("Plan", doc, &export()).unwrap(), "Plan.docx");
        assert_eq!(
            local_name("Plan.DOCX", doc, &export()).unwrap(),
            "Plan.DOCX"
        );
        assert_eq!(
            local_name("photo.jpg", "image/jpeg", &export()).unwrap(),
            "photo.jpg"
        );
    }

    #[test]
    fn collisions_get_a_counter_before_the_extension() {
        assert_eq!(numbered_name("a.tar.gz", 0), "a.tar.gz");
        assert_eq!(numbered_name("a.txt", 2), "a (2).txt");
        assert_eq!(numbered_name("Makefile", 1), "Makefile (1)");
    }
}
