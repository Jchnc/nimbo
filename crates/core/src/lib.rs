//! Shared domain types: identifiers, file entries, classification, sorting,
//! filtering, navigation targets and locale-agnostic formatting helpers.
//!
//! This crate performs no I/O and has no UI dependencies.

mod drive_link;
mod entry;
mod file_type;
mod filter;
mod format;
mod fuzzy;
mod id;
mod kind;
mod search_filters;
mod sort;
mod view;

pub use drive_link::DriveLink;
pub use entry::FileEntry;
pub use file_type::FileType;
pub use filter::FileFilter;
pub use format::{DayRelation, Eta, FormattedSize, SizeUnit, day_relation, eta, format_size};
pub use fuzzy::{Matcher, fold, fuzzy_score, score as fuzzy_score_folded};
pub use id::{AccountId, DriveId, FileId};
pub use kind::{FOLDER_MIME, FileKind, extension_label};
pub use search_filters::{DatePreset, EntryFilters, OwnerFilter, ResolvedFilters};
pub use sort::{SortDirection, SortKey, SortOrder};
pub use view::View;
