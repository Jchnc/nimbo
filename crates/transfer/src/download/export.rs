//! Export of Google-native files (`files.export`).

use nimbo_config::Export;
use nimbo_core::FOLDER_MIME;
use nimbo_drive_api::model::DriveFile;
use reqwest::header::ACCEPT_ENCODING;
use tokio::io::AsyncWriteExt;

use super::part_path;
use crate::error::TransferError;
use crate::job::{Job, Outcome};
use crate::net::{api_url, network_error};

const GOOGLE_APPS_PREFIX: &str = "application/vnd.google-apps.";
const SHORTCUT_MIME: &str = "application/vnd.google-apps.shortcut";

/// Media types of the export formats the configuration may name. This is
/// protocol data (IANA types Drive understands), so it lives in code rather
/// than in the user configuration, which only picks the extension.
const FORMATS: &[(&str, &str)] = &[
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    ("odt", "application/vnd.oasis.opendocument.text"),
    ("ods", "application/vnd.oasis.opendocument.spreadsheet"),
    ("odp", "application/vnd.oasis.opendocument.presentation"),
    ("rtf", "application/rtf"),
    ("epub", "application/epub+zip"),
    ("pdf", "application/pdf"),
    ("txt", "text/plain"),
    ("md", "text/markdown"),
    ("html", "text/html"),
    ("zip", "application/zip"),
    ("csv", "text/csv"),
    ("tsv", "text/tab-separated-values"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("svg", "image/svg+xml"),
];

/// The format a native file is exported in.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub extension: String,
    pub mime: &'static str,
}

/// Whether `mime_type` is a Google-native document that has to be exported
/// rather than downloaded (folders and shortcuts excluded).
pub(crate) fn is_native(mime_type: &str) -> bool {
    mime_type.starts_with(GOOGLE_APPS_PREFIX)
        && mime_type != FOLDER_MIME
        && mime_type != SHORTCUT_MIME
}

/// The configured export format for a native `mime_type`.
pub(crate) fn target_for(mime_type: &str, export: &Export) -> Result<Target, TransferError> {
    let format = match mime_type.strip_prefix(GOOGLE_APPS_PREFIX) {
        Some("document") => &export.document,
        Some("spreadsheet") => &export.spreadsheet,
        Some("presentation") => &export.presentation,
        Some("drawing") => &export.drawing,
        _ => {
            return Err(TransferError::UnsupportedExport {
                mime_type: mime_type.to_owned(),
                format: String::new(),
            });
        }
    };
    let extension = format.trim().trim_start_matches('.').to_ascii_lowercase();
    FORMATS
        .iter()
        .find(|(known, _)| *known == extension)
        .map(|(_, mime)| Target { extension, mime })
        .ok_or_else(|| TransferError::UnsupportedExport {
            mime_type: mime_type.to_owned(),
            format: format.clone(),
        })
}

/// Exports `meta` into the destination. Exports are not resumable: a pause
/// discards the partial file and the next run starts over.
pub(super) async fn run(job: &Job, meta: &DriveFile) -> Result<Outcome, TransferError> {
    let record = job.record()?;
    let target = target_for(&meta.mime_type, &job.config.export)?;
    let url = api_url(
        &job.client,
        &["files", meta.id.as_str(), "export"],
        &[("mimeType", target.mime)],
    )?;
    let mut response = job
        .client
        .send_authorized(|http| http.get(url.clone()).header(ACCEPT_ENCODING, "identity"))
        .await?;
    let expected = response.content_length().unwrap_or(0);
    job.update(|record| record.total_bytes = expected);

    let part = part_path(&record.local_path);
    let io = |source| TransferError::io(&part, source);
    let mut file = tokio::fs::File::create(&part).await.map_err(io)?;
    let mut written = 0u64;
    while let Some(frame) = response.chunk().await.map_err(network_error)? {
        file.write_all(&frame).await.map_err(io)?;
        written += frame.len() as u64;
        job.progress(written);
        if job.pause_requested() {
            drop(file);
            // Best effort: the file is rewritten on the next run anyway.
            let _ = tokio::fs::remove_file(&part).await;
            job.update(|record| record.done_bytes = 0);
            return Ok(Outcome::Paused);
        }
    }
    file.flush().await.map_err(io)?;
    drop(file);
    tokio::fs::rename(&part, &record.local_path)
        .await
        .map_err(|source| TransferError::io(&record.local_path, source))?;
    job.update(|record| record.total_bytes = written);
    job.progress(written);
    Ok(Outcome::Done {
        md5_verified: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn export(document: &str) -> Export {
        Export {
            document: document.to_owned(),
            spreadsheet: "xlsx".to_owned(),
            presentation: "pptx".to_owned(),
            drawing: "png".to_owned(),
        }
    }

    #[test]
    fn maps_native_types_to_configured_formats() {
        let doc = target_for("application/vnd.google-apps.document", &export(".PDF")).unwrap();
        assert_eq!(doc.extension, "pdf");
        assert_eq!(doc.mime, "application/pdf");
        let drawing = target_for("application/vnd.google-apps.drawing", &export("docx")).unwrap();
        assert_eq!(drawing.mime, "image/png");
    }

    #[test]
    fn rejects_unknown_formats_and_types() {
        assert!(target_for("application/vnd.google-apps.document", &export("exe")).is_err());
        assert!(target_for("application/vnd.google-apps.form", &export("docx")).is_err());
    }

    #[test]
    fn classifies_native_mimes() {
        assert!(is_native("application/vnd.google-apps.spreadsheet"));
        assert!(!is_native(FOLDER_MIME));
        assert!(!is_native(SHORTCUT_MIME));
        assert!(!is_native("application/pdf"));
    }
}
