//! What a selection can be asked to do. The floating bar, the context menu
//! and the keyboard all offer subsets of the same commands; this module owns
//! which are offered for a given selection, and how they are named and drawn.

use crate::assets::IconName;

/// An action on the current selection, run by
/// [`DriveModel::run`](crate::drive_model::DriveModel::run).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Open,
    OpenInBrowser,
    CopyLink,
    Download,
    Move,
    Share,
    /// Makes the entry public as viewer and copies the link.
    SharePublic,
    /// Renames in a dialog.
    Rename,
    /// Renames in the name cell (F2).
    RenameInline,
    Trash,
    Restore,
    DeleteForever,
    Star,
    Unstar,
}

impl Command {
    /// A stable name for element ids.
    pub fn id(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::OpenInBrowser => "open-in-browser",
            Self::CopyLink => "copy-link",
            Self::Download => "download",
            Self::Move => "move",
            Self::Share => "share",
            Self::SharePublic => "share-public",
            Self::Rename | Self::RenameInline => "rename",
            Self::Trash => "trash",
            Self::Restore => "restore",
            Self::DeleteForever => "delete-forever",
            Self::Star => "star",
            Self::Unstar => "unstar",
        }
    }

    /// Key of the label.
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Open => "context_menu.open",
            Self::OpenInBrowser => "context_menu.open_in_browser",
            Self::CopyLink => "context_menu.copy_link",
            Self::Download => "selection.download",
            Self::Move => "selection.move",
            Self::Share => "selection.share",
            Self::SharePublic => "context_menu.share_public",
            Self::Rename | Self::RenameInline => "selection.rename",
            Self::Trash => "selection.trash",
            Self::Restore => "selection.restore",
            Self::DeleteForever => "selection.delete_permanently",
            Self::Star => "context_menu.star",
            Self::Unstar => "context_menu.unstar",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::Open => IconName::Folder,
            Self::OpenInBrowser => IconName::ExternalLink,
            Self::CopyLink => IconName::Link,
            Self::Download => IconName::Download,
            Self::Move => IconName::ArrowRight,
            Self::Share => IconName::Share,
            Self::SharePublic => IconName::Globe,
            Self::Rename | Self::RenameInline => IconName::Pencil,
            Self::Trash | Self::DeleteForever => IconName::Trash,
            Self::Restore => IconName::RotateCcw,
            Self::Star | Self::Unstar => IconName::Star,
        }
    }

    /// Whether the command destroys data and is drawn in the danger color.
    pub fn is_destructive(self) -> bool {
        self == Self::DeleteForever
    }
}

/// A command and whether it can run for the current selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    pub command: Command,
    pub enabled: bool,
}

impl Item {
    fn on(command: Command) -> Self {
        Self {
            command,
            enabled: true,
        }
    }

    fn when(command: Command, enabled: bool) -> Self {
        Self { command, enabled }
    }
}

/// The buttons of the floating bar for `count` selected entries. Rename and
/// share work on one entry at a time, so they are disabled for more. In the
/// trash, entries can only be downloaded, restored or deleted for good.
pub fn bar(count: usize, in_trash: bool) -> Vec<Item> {
    let single = count == 1;
    if in_trash {
        return vec![
            Item::on(Command::Download),
            Item::on(Command::Restore),
            Item::on(Command::DeleteForever),
        ];
    }
    vec![
        Item::on(Command::Download),
        Item::on(Command::Move),
        Item::when(Command::Share, single),
        Item::when(Command::Rename, single),
        Item::on(Command::Trash),
    ]
}

/// The groups of the context menu, separated by rules. Unlike the bar, the
/// menu leaves out what does not apply instead of disabling it.
pub fn menu(count: usize, in_trash: bool, all_starred: bool) -> Vec<Vec<Command>> {
    let single = count == 1;
    if in_trash {
        return vec![
            vec![Command::Download],
            vec![Command::Restore, Command::DeleteForever],
        ];
    }
    let mut groups = Vec::new();
    if single {
        groups.push(vec![
            Command::Open,
            Command::OpenInBrowser,
            Command::CopyLink,
        ]);
    }
    let mut manage = vec![Command::Download, Command::Move];
    if single {
        manage.extend([Command::Share, Command::SharePublic, Command::Rename]);
    }
    groups.push(manage);
    groups.push(vec![if all_starred {
        Command::Unstar
    } else {
        Command::Star
    }]);
    groups.push(vec![Command::Trash]);
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled(items: &[Item]) -> Vec<(Command, bool)> {
        items.iter().map(|i| (i.command, i.enabled)).collect()
    }

    #[test]
    fn bar_disables_rename_and_share_for_several_entries() {
        let one = bar(1, false);
        assert!(one.iter().all(|item| item.enabled));
        let many = bar(3, false);
        assert_eq!(
            enabled(&many),
            [
                (Command::Download, true),
                (Command::Move, true),
                (Command::Share, false),
                (Command::Rename, false),
                (Command::Trash, true),
            ]
        );
    }

    #[test]
    fn bar_swaps_the_trash_button_for_restore_and_delete_in_the_trash() {
        let commands: Vec<_> = bar(2, true).iter().map(|i| i.command).collect();
        assert_eq!(
            commands,
            [Command::Download, Command::Restore, Command::DeleteForever]
        );
    }

    #[test]
    fn menu_for_one_entry_has_the_link_actions() {
        let groups = menu(1, false, false);
        assert_eq!(
            groups[0],
            [Command::Open, Command::OpenInBrowser, Command::CopyLink]
        );
        assert!(groups.iter().flatten().any(|c| *c == Command::Rename));
        assert_eq!(groups.last().unwrap(), &[Command::Trash]);
    }

    #[test]
    fn menu_for_several_entries_drops_single_entry_actions() {
        let all: Vec<Command> = menu(4, false, false).into_iter().flatten().collect();
        for single_only in [
            Command::Open,
            Command::OpenInBrowser,
            Command::CopyLink,
            Command::SharePublic,
            Command::Share,
            Command::Rename,
        ] {
            assert!(!all.contains(&single_only), "{single_only:?}");
        }
        assert!(all.contains(&Command::Move));
    }

    #[test]
    fn menu_offers_unstar_only_when_everything_is_starred() {
        let has = |all_starred, command| {
            menu(2, false, all_starred)
                .into_iter()
                .flatten()
                .any(|c| c == command)
        };
        assert!(has(false, Command::Star) && !has(false, Command::Unstar));
        assert!(has(true, Command::Unstar) && !has(true, Command::Star));
    }

    #[test]
    fn trash_menu_only_restores_or_deletes() {
        let all: Vec<Command> = menu(1, true, false).into_iter().flatten().collect();
        assert_eq!(
            all,
            [Command::Download, Command::Restore, Command::DeleteForever]
        );
    }
}
