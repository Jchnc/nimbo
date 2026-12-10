//! The `q` of an advanced search: text, file type, modification date and owner.

use jiff::Timestamp;
use nimbo_core::{FOLDER_MIME, FileFilter, OwnerFilter};

use crate::query::{Query, escape_literal};

/// MIME types of the Documents filter: Google's own editors, PDF, plain text
/// and the office formats the type column calls documents.
const DOCUMENT_MIMES: &[&str] = &[
    "application/vnd.google-apps.document",
    "application/vnd.google-apps.spreadsheet",
    "application/vnd.google-apps.presentation",
    "application/vnd.google-apps.drawing",
    "application/vnd.google-apps.form",
    "application/pdf",
    "text/plain",
    "text/markdown",
    "text/csv",
    "application/rtf",
    "application/msword",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.oasis.opendocument.text",
    "application/vnd.ms-excel",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.oasis.opendocument.spreadsheet",
    "application/vnd.ms-powerpoint",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    "application/vnd.oasis.opendocument.presentation",
];

const ARCHIVE_MIMES: &[&str] = &[
    "application/zip",
    "application/x-zip-compressed",
    "application/vnd.rar",
    "application/x-rar-compressed",
    "application/x-7z-compressed",
    "application/x-tar",
    "application/gzip",
    "application/x-gzip",
];

/// What an advanced search asks Drive for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchSpec {
    /// Words to look for; blank looks for nothing in particular.
    pub text: String,
    /// Look inside files, not only at their names.
    pub in_contents: bool,
    pub kind: FileFilter,
    /// Only items modified after this moment.
    pub modified_after: Option<Timestamp>,
    pub owner: Option<OwnerFilter>,
}

impl SearchSpec {
    /// A name search for `text` with no other filter.
    pub fn name(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

impl Query {
    /// The non-trashed items matching every part of `spec`.
    ///
    /// The file type is a superset of what the app calls that type (Drive
    /// knows MIME types, the app also looks at extensions), so callers keep
    /// filtering what comes back.
    pub fn search(spec: &SearchSpec) -> Self {
        let mut clauses = vec!["trashed=false".to_owned()];
        let text = spec.text.trim();
        if !text.is_empty() {
            let field = if spec.in_contents { "fullText" } else { "name" };
            clauses.push(format!("{field} contains '{}'", escape_literal(text)));
        }
        clauses.extend(mime_clause(spec.kind));
        if let Some(after) = spec.modified_after {
            clauses.push(format!(
                "modifiedTime > '{}'",
                after.strftime("%Y-%m-%dT%H:%M:%SZ")
            ));
        }
        match spec.owner {
            Some(OwnerFilter::Me) => clauses.push("'me' in owners".to_owned()),
            Some(OwnerFilter::Others) => clauses.push("not 'me' in owners".to_owned()),
            None => {}
        }
        Self::raw(clauses.join(" and "))
    }
}

fn mime_clause(kind: FileFilter) -> Option<String> {
    let any_of = |mimes: &[&str]| {
        let alternatives: Vec<String> = mimes
            .iter()
            .map(|mime| format!("mimeType = '{}'", escape_literal(mime)))
            .collect();
        format!("({})", alternatives.join(" or "))
    };
    match kind {
        FileFilter::All => None,
        FileFilter::Folders => Some(any_of(&[FOLDER_MIME])),
        FileFilter::Videos => Some("mimeType contains 'video/'".to_owned()),
        FileFilter::Images => Some("mimeType contains 'image/'".to_owned()),
        FileFilter::Audio => Some("mimeType contains 'audio/'".to_owned()),
        FileFilter::Documents => Some(any_of(DOCUMENT_MIMES)),
        FileFilter::Archives => Some(any_of(ARCHIVE_MIMES)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search(spec: &SearchSpec) -> String {
        Query::search(spec).as_str().to_owned()
    }

    #[test]
    fn a_name_search_matches_names_only() {
        assert_eq!(
            search(&SearchSpec::name("report")),
            "trashed=false and name contains 'report'"
        );
    }

    #[test]
    fn contents_search_uses_full_text() {
        let spec = SearchSpec {
            text: "budget".into(),
            in_contents: true,
            ..SearchSpec::default()
        };
        assert_eq!(
            search(&spec),
            "trashed=false and fullText contains 'budget'"
        );
    }

    #[test]
    fn blank_text_adds_no_clause() {
        assert_eq!(search(&SearchSpec::name("  ")), "trashed=false");
    }

    #[test]
    fn quotes_and_backslashes_are_escaped() {
        let spec = SearchSpec {
            text: r"O'Neil \ co".into(),
            in_contents: true,
            ..SearchSpec::default()
        };
        assert_eq!(
            search(&spec),
            r"trashed=false and fullText contains 'O\'Neil \\ co'"
        );
        let injection = SearchSpec::name("x' or name contains 'y");
        assert_eq!(
            search(&injection),
            r"trashed=false and name contains 'x\' or name contains \'y'"
        );
    }

    #[test]
    fn modified_filter_is_an_rfc3339_instant() {
        let spec = SearchSpec {
            modified_after: Some("2026-12-03T18:41:07.250Z".parse().expect("timestamp")),
            ..SearchSpec::default()
        };
        assert_eq!(
            search(&spec),
            "trashed=false and modifiedTime > '2026-12-03T18:41:07Z'"
        );
    }

    #[test]
    fn owner_filters() {
        let owner = |owner| SearchSpec {
            owner: Some(owner),
            ..SearchSpec::default()
        };
        assert_eq!(
            search(&owner(OwnerFilter::Me)),
            "trashed=false and 'me' in owners"
        );
        assert_eq!(
            search(&owner(OwnerFilter::Others)),
            "trashed=false and not 'me' in owners"
        );
    }

    #[test]
    fn file_types_become_mime_clauses() {
        let kind = |kind| {
            search(&SearchSpec {
                kind,
                ..SearchSpec::default()
            })
        };
        assert_eq!(kind(FileFilter::All), "trashed=false");
        assert_eq!(
            kind(FileFilter::Folders),
            "trashed=false and (mimeType = 'application/vnd.google-apps.folder')"
        );
        assert_eq!(
            kind(FileFilter::Images),
            "trashed=false and mimeType contains 'image/'"
        );
        assert_eq!(
            kind(FileFilter::Videos),
            "trashed=false and mimeType contains 'video/'"
        );
        assert_eq!(
            kind(FileFilter::Audio),
            "trashed=false and mimeType contains 'audio/'"
        );
        let documents = kind(FileFilter::Documents);
        assert!(documents.contains("mimeType = 'application/pdf' or "));
        assert!(documents.contains("mimeType = 'application/vnd.google-apps.document'"));
        let archives = kind(FileFilter::Archives);
        assert!(archives.contains("mimeType = 'application/zip' or "));
    }

    #[test]
    fn every_part_is_combined_with_and() {
        let spec = SearchSpec {
            text: "plan".into(),
            in_contents: true,
            kind: FileFilter::Images,
            modified_after: Some("2026-01-01T00:00:00Z".parse().expect("timestamp")),
            owner: Some(OwnerFilter::Me),
        };
        assert_eq!(
            search(&spec),
            "trashed=false and fullText contains 'plan' and mimeType contains 'image/' \
             and modifiedTime > '2026-01-01T00:00:00Z' and 'me' in owners"
        );
    }
}
