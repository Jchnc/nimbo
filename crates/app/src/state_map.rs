//! Conversions between the app's own types and the plain ones stored in
//! `state.toml`.

use nimbo_config::{SavedView, SortColumn, SortDir, SortState};
use nimbo_core::{FileId, SortDirection, SortKey, SortOrder, View};

pub fn sort_to_state(order: SortOrder) -> SortState {
    SortState {
        column: match order.key {
            SortKey::Name => SortColumn::Name,
            SortKey::Modified => SortColumn::Modified,
            SortKey::Size => SortColumn::Size,
            SortKey::Kind => SortColumn::Kind,
        },
        direction: match order.direction {
            SortDirection::Ascending => SortDir::Ascending,
            SortDirection::Descending => SortDir::Descending,
        },
    }
}

pub fn sort_from_state(state: SortState) -> SortOrder {
    let key = match state.column {
        SortColumn::Name => SortKey::Name,
        SortColumn::Modified => SortKey::Modified,
        SortColumn::Size => SortKey::Size,
        SortColumn::Kind => SortKey::Kind,
    };
    let direction = match state.direction {
        SortDir::Ascending => SortDirection::Ascending,
        SortDir::Descending => SortDirection::Descending,
    };
    SortOrder::new(key, direction)
}

pub fn view_to_saved(view: &View) -> SavedView {
    match view {
        View::Folder(id) => SavedView::Folder(id.as_str().to_owned()),
        View::MyDriveRoot => SavedView::MyDrive,
        View::Recent => SavedView::Recent,
        View::Starred => SavedView::Starred,
        View::SharedWithMe => SavedView::SharedWithMe,
        View::SharedDrives => SavedView::SharedDrives,
        View::Trash => SavedView::Trash,
        // A maintenance view is not a place to come back to.
        View::Cleanup => SavedView::MyDrive,
    }
}

pub fn view_from_saved(saved: SavedView) -> View {
    match saved {
        SavedView::Folder(id) => View::Folder(FileId::new(id)),
        SavedView::MyDrive => View::MyDriveRoot,
        SavedView::Recent => View::Recent,
        SavedView::Starred => View::Starred,
        SavedView::SharedWithMe => View::SharedWithMe,
        SavedView::SharedDrives => View::SharedDrives,
        SavedView::Trash => View::Trash,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sort_order_survives_the_round_trip() {
        for key in [
            SortKey::Name,
            SortKey::Modified,
            SortKey::Size,
            SortKey::Kind,
        ] {
            for direction in [SortDirection::Ascending, SortDirection::Descending] {
                let order = SortOrder::new(key, direction);
                assert_eq!(sort_from_state(sort_to_state(order)), order);
            }
        }
    }

    #[test]
    fn every_view_survives_the_round_trip() {
        for view in [
            View::Folder(FileId::new("abc")),
            View::MyDriveRoot,
            View::Recent,
            View::Starred,
            View::SharedWithMe,
            View::SharedDrives,
            View::Trash,
        ] {
            assert_eq!(view_from_saved(view_to_saved(&view)), view);
        }
    }
}
