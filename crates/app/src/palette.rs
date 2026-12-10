//! What the command palette lists and in which order: the commands, the
//! folders of the cache matched by name and path, and what was used lately.
//! Nothing here draws or touches the disk, so it can be tested on its own.

use std::collections::HashMap;

use nimbo_cache::FolderRow;
use nimbo_config::ViewMode;
use nimbo_core::{AccountId, FileId, Matcher, View, fold, fuzzy_score_folded};

/// How a folder's own name weighs against its path when both match.
const NAME_WEIGHT: u32 = 2;
/// Score added to the most recent entry; each older one gets less.
const RECENT_BONUS: u32 = 400;
const RECENT_BONUS_STEP: u32 = 25;
/// Below this many folders a search runs on one thread.
const PARALLEL_THRESHOLD: usize = 4096;
/// Most threads one search uses.
const MAX_SEARCH_THREADS: usize = 8;
/// Marks a path whose upper folders are not cached.
const UNKNOWN_ANCESTORS: &str = "…";
const PATH_SEPARATOR: &str = "/";
/// Stops a path that loops back on itself.
const MAX_DEPTH: usize = 64;

/// Something the palette can do besides opening a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteCommand {
    NewFolder,
    UploadFiles,
    UploadFolder,
    Go(View),
    SwitchAccount(AccountId),
    ToggleDetails,
    ViewMode(ViewMode),
    /// A theme by id.
    Theme(String),
    /// An accent by id.
    Accent(String),
    EmptyTrash,
    /// Lock the account on screen.
    LockNow,
    /// Lock every account that has App Lock on.
    LockAll,
    /// Open the security settings of the account on screen.
    Security,
}

impl PaletteCommand {
    /// A stable name, for remembering what was used.
    pub fn id(&self) -> String {
        match self {
            Self::NewFolder => "new_folder".into(),
            Self::UploadFiles => "upload_files".into(),
            Self::UploadFolder => "upload_folder".into(),
            Self::Go(view) => format!("go:{}", view_name(view)),
            Self::SwitchAccount(id) => format!("account:{}", id.as_str()),
            Self::ToggleDetails => "toggle_details".into(),
            Self::ViewMode(mode) => format!("view_mode:{}", mode_name(*mode)),
            Self::Theme(id) => format!("theme:{id}"),
            Self::Accent(id) => format!("accent:{id}"),
            Self::EmptyTrash => "empty_trash".into(),
            Self::LockNow => "lock_now".into(),
            Self::LockAll => "lock_all".into(),
            Self::Security => "security".into(),
        }
    }
}

fn view_name(view: &View) -> &str {
    match view {
        View::Folder(_) => "folder",
        View::MyDriveRoot => "my_drive",
        View::Recent => "recent",
        View::Starred => "starred",
        View::SharedWithMe => "shared_with_me",
        View::SharedDrives => "shared_drives",
        View::Trash => "trash",
        View::Cleanup => "cleanup",
    }
}

fn mode_name(mode: ViewMode) -> &'static str {
    match mode {
        ViewMode::Table => "table",
        ViewMode::Compact => "compact",
        ViewMode::Grid => "grid",
    }
}

/// A command with its translated label, which is what the query is matched
/// against.
#[derive(Debug, Clone)]
pub struct Labeled {
    pub command: PaletteCommand,
    pub label: String,
    folded: Vec<char>,
}

impl Labeled {
    pub fn new(command: PaletteCommand, label: String) -> Self {
        let folded = fold(&label);
        Self {
            command,
            label,
            folded,
        }
    }
}

/// A folder the palette can open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderHit {
    pub id: FileId,
    pub name: String,
    /// The folders above it, from My Drive down, for display.
    pub parent_path: String,
    pub score: u32,
}

struct Candidate {
    id: FileId,
    name: String,
    parent_path: String,
    name_folded: Vec<char>,
    path_folded: Vec<char>,
}

/// Every folder of the cache with its path, ready to be searched.
#[derive(Default)]
pub struct FolderIndex {
    candidates: Vec<Candidate>,
    by_id: HashMap<FileId, usize>,
}

impl FolderIndex {
    /// Builds the index from the cache's folders. `root` is My Drive's own
    /// folder, which is not listed itself and starts every path as
    /// `root_label`.
    pub fn build(rows: Vec<FolderRow>, root: Option<&FileId>, root_label: &str) -> Self {
        let parents: HashMap<&FileId, &FolderRow> = rows.iter().map(|row| (&row.id, row)).collect();
        let mut candidates = Vec::with_capacity(rows.len());
        for row in &rows {
            if Some(&row.id) == root {
                continue;
            }
            let parent_path = parent_path(row, &parents, root, root_label);
            let full = format!("{parent_path}{PATH_SEPARATOR}{}", row.name);
            candidates.push(Candidate {
                id: row.id.clone(),
                name_folded: fold(&row.name),
                path_folded: fold(&full),
                name: row.name.clone(),
                parent_path,
            });
        }
        let by_id = candidates
            .iter()
            .enumerate()
            .map(|(index, candidate)| (candidate.id.clone(), index))
            .collect();
        Self { candidates, by_id }
    }

    /// The folder with this id, unscored.
    pub fn get(&self, id: &FileId) -> Option<FolderHit> {
        let candidate = &self.candidates[*self.by_id.get(id)?];
        Some(hit_of(candidate, 0))
    }

    /// The best `limit` folders for `query`: every word of it must match the
    /// name or the path, in order and case- and accent-insensitively.
    pub fn search(&self, query: &str, limit: usize) -> Vec<FolderHit> {
        let words: Vec<Vec<char>> = query.split_whitespace().map(fold).collect();
        if words.is_empty() || limit == 0 {
            return Vec::new();
        }
        let mut scored = self.score_all(&words);
        let order = |a: &(u32, usize), b: &(u32, usize)| {
            b.0.cmp(&a.0).then_with(|| {
                let (a, b) = (&self.candidates[a.1], &self.candidates[b.1]);
                a.path_folded
                    .len()
                    .cmp(&b.path_folded.len())
                    .then_with(|| a.name.cmp(&b.name))
            })
        };
        if scored.len() > limit {
            scored.select_nth_unstable_by(limit, order);
            scored.truncate(limit);
        }
        scored.sort_by(order);
        scored
            .into_iter()
            .map(|(score, index)| hit_of(&self.candidates[index], score))
            .collect()
    }
}

impl FolderIndex {
    /// The score of every folder that matches all of `words`, with its
    /// position. Large indexes are split across threads.
    fn score_all(&self, words: &[Vec<char>]) -> Vec<(u32, usize)> {
        let threads = if self.candidates.len() < PARALLEL_THRESHOLD {
            1
        } else {
            std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(MAX_SEARCH_THREADS)
        };
        let chunk = self.candidates.len().div_ceil(threads).max(1);
        std::thread::scope(|scope| {
            let workers: Vec<_> = self
                .candidates
                .chunks(chunk)
                .enumerate()
                .map(|(number, part)| scope.spawn(move || score_chunk(part, number * chunk, words)))
                .collect();
            workers
                .into_iter()
                .flat_map(|worker| worker.join().unwrap_or_default())
                .collect()
        })
    }
}

fn score_chunk(part: &[Candidate], offset: usize, words: &[Vec<char>]) -> Vec<(u32, usize)> {
    let mut matcher = Matcher::new();
    let mut scored = Vec::new();
    'candidates: for (position, candidate) in part.iter().enumerate() {
        let mut total = 0;
        for word in words {
            // A name that matches almost always beats the same word matched
            // in the longer path, so the path is only tried when it does not.
            let score = match matcher.score(word, &candidate.name_folded) {
                Some(score) => score * NAME_WEIGHT,
                None => match matcher.score(word, &candidate.path_folded) {
                    Some(score) => score,
                    None => continue 'candidates,
                },
            };
            total += score;
        }
        scored.push((total, offset + position));
    }
    scored
}

fn hit_of(candidate: &Candidate, score: u32) -> FolderHit {
    FolderHit {
        id: candidate.id.clone(),
        name: candidate.name.clone(),
        parent_path: candidate.parent_path.clone(),
        score,
    }
}

/// The path of the folders above `row`, starting with `root_label` when the
/// walk reaches My Drive.
fn parent_path(
    row: &FolderRow,
    folders: &HashMap<&FileId, &FolderRow>,
    root: Option<&FileId>,
    root_label: &str,
) -> String {
    let mut names = Vec::new();
    let mut parent = row.parent_id.as_ref();
    let mut reached_root = false;
    while let Some(id) = parent {
        if Some(id) == root {
            reached_root = true;
            break;
        }
        let Some(folder) = folders.get(id) else {
            break;
        };
        names.push(folder.name.as_str());
        if names.len() >= MAX_DEPTH {
            break;
        }
        parent = folder.parent_id.as_ref();
    }
    names.push(if reached_root || row.parent_id.is_none() {
        root_label
    } else {
        UNKNOWN_ANCESTORS
    });
    names.reverse();
    names.join(PATH_SEPARATOR)
}

/// A thing the palette remembers having opened or run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecentKey {
    Command(String),
    Folder(FileId),
}

/// The entries used lately, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recents {
    keys: Vec<RecentKey>,
}

const COMMAND_PREFIX: &str = "cmd:";
const FOLDER_PREFIX: &str = "folder:";

impl Recents {
    /// Reads what [`to_text`](Self::to_text) wrote; lines it does not know are
    /// skipped.
    pub fn from_text(text: &str, limit: usize) -> Self {
        let keys = text
            .lines()
            .filter_map(|line| {
                if let Some(id) = line.strip_prefix(COMMAND_PREFIX) {
                    Some(RecentKey::Command(id.to_owned()))
                } else {
                    line.strip_prefix(FOLDER_PREFIX)
                        .map(|id| RecentKey::Folder(FileId::new(id)))
                }
            })
            .take(limit)
            .collect();
        Self { keys }
    }

    pub fn to_text(&self) -> String {
        self.keys
            .iter()
            .map(|key| match key {
                RecentKey::Command(id) => format!("{COMMAND_PREFIX}{id}"),
                RecentKey::Folder(id) => format!("{FOLDER_PREFIX}{}", id.as_str()),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Moves `key` to the front, keeping at most `limit` entries.
    pub fn touch(&mut self, key: RecentKey, limit: usize) {
        self.keys.retain(|existing| existing != &key);
        self.keys.insert(0, key);
        self.keys.truncate(limit);
    }

    fn position(&self, key: &RecentKey) -> Option<usize> {
        self.keys.iter().position(|existing| existing == key)
    }

    fn bonus(&self, key: &RecentKey) -> u32 {
        self.position(key).map_or(0, |position| {
            let step = u32::try_from(position).unwrap_or(u32::MAX);
            RECENT_BONUS.saturating_sub(step.saturating_mul(RECENT_BONUS_STEP))
        })
    }
}

/// One line of the palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    /// An index into the commands given to [`rank`].
    Command {
        index: usize,
        recent: bool,
    },
    Folder {
        hit: FolderHit,
        recent: bool,
    },
    /// Searches the whole drive for the query.
    SearchEverywhere(String),
}

impl Hit {
    pub fn is_recent(&self) -> bool {
        match self {
            Self::Command { recent, .. } | Self::Folder { recent, .. } => *recent,
            Self::SearchEverywhere(_) => false,
        }
    }
}

/// Orders what the palette shows for `query`, at most `limit` lines.
///
/// With no query: what was used lately, then the other commands. With one:
/// commands and `folders` (already matched against it) by score, recently
/// used ones favoured, and a last line to search the whole drive.
pub fn rank(
    commands: &[Labeled],
    folders: Vec<FolderHit>,
    index: Option<&FolderIndex>,
    recents: &Recents,
    query: &str,
    limit: usize,
) -> Vec<Hit> {
    let query = query.trim();
    if query.is_empty() {
        return browse(commands, index, recents, limit);
    }
    let folded = fold(query);
    let mut scored: Vec<(u32, Hit)> = Vec::new();
    for (position, labeled) in commands.iter().enumerate() {
        let Some(score) = fuzzy_score_folded(&folded, &labeled.folded) else {
            continue;
        };
        let key = RecentKey::Command(labeled.command.id());
        let bonus = recents.bonus(&key);
        scored.push((
            score + bonus,
            Hit::Command {
                index: position,
                recent: bonus > 0,
            },
        ));
    }
    for hit in folders {
        let bonus = recents.bonus(&RecentKey::Folder(hit.id.clone()));
        scored.push((
            hit.score + bonus,
            Hit::Folder {
                recent: bonus > 0,
                hit,
            },
        ));
    }
    scored.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    let mut hits: Vec<Hit> = scored
        .into_iter()
        .map(|(_, hit)| hit)
        .take(limit.saturating_sub(1))
        .collect();
    hits.push(Hit::SearchEverywhere(query.to_owned()));
    hits
}

fn browse(
    commands: &[Labeled],
    index: Option<&FolderIndex>,
    recents: &Recents,
    limit: usize,
) -> Vec<Hit> {
    let mut hits = Vec::new();
    let mut shown = vec![false; commands.len()];
    for key in &recents.keys {
        match key {
            RecentKey::Command(id) => {
                if let Some(position) = commands
                    .iter()
                    .position(|labeled| labeled.command.id() == *id)
                {
                    shown[position] = true;
                    hits.push(Hit::Command {
                        index: position,
                        recent: true,
                    });
                }
            }
            RecentKey::Folder(id) => {
                if let Some(hit) = index.and_then(|index| index.get(id)) {
                    hits.push(Hit::Folder { hit, recent: true });
                }
            }
        }
    }
    hits.extend(
        shown
            .iter()
            .enumerate()
            .filter(|(_, shown)| !**shown)
            .map(|(index, _)| Hit::Command {
                index,
                recent: false,
            }),
    );
    hits.truncate(limit);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, name: &str, parent: Option<&str>) -> FolderRow {
        FolderRow {
            id: FileId::new(id),
            name: name.to_owned(),
            parent_id: parent.map(FileId::new),
        }
    }

    fn index() -> FolderIndex {
        let root = FileId::new("root");
        FolderIndex::build(
            vec![
                row("work", "Trabajo", Some("root")),
                row("proj", "Proyectos", Some("work")),
                row("assets", "Assets", Some("proj")),
                row("photos", "Fotos", Some("root")),
                row("orphan", "Huérfana", Some("missing")),
            ],
            Some(&root),
            "Mi unidad",
        )
    }

    fn commands() -> Vec<Labeled> {
        vec![
            Labeled::new(PaletteCommand::NewFolder, "Nueva carpeta".into()),
            Labeled::new(PaletteCommand::UploadFiles, "Subir archivos".into()),
            Labeled::new(PaletteCommand::Go(View::Trash), "Ir a la papelera".into()),
        ]
    }

    fn names(hits: &[FolderHit]) -> Vec<&str> {
        hits.iter().map(|hit| hit.name.as_str()).collect()
    }

    #[test]
    fn paths_start_at_my_drive() {
        let hits = index().search("assets", 5);
        assert_eq!(hits[0].parent_path, "Mi unidad/Trabajo/Proyectos");
        let top = index().search("trabajo", 1);
        assert_eq!(top[0].parent_path, "Mi unidad");
    }

    #[test]
    fn a_folder_with_uncached_ancestors_says_so() {
        let hits = index().search("huerfana", 5);
        assert_eq!(names(&hits), ["Huérfana"]);
        assert_eq!(hits[0].parent_path, "…");
    }

    #[test]
    fn the_root_is_not_a_result() {
        let root = FileId::new("root");
        let index = FolderIndex::build(
            vec![row("root", "My Drive", None), row("a", "A", Some("root"))],
            Some(&root),
            "Mi unidad",
        );
        assert!(index.get(&FileId::new("root")).is_none());
        assert!(index.get(&FileId::new("a")).is_some());
    }

    #[test]
    fn matching_ignores_case_and_accents() {
        assert_eq!(names(&index().search("HUERFANA", 5)), ["Huérfana"]);
    }

    #[test]
    fn words_may_match_the_path() {
        let hits = index().search("trabajo assets", 5);
        assert_eq!(names(&hits), ["Assets"]);
    }

    #[test]
    fn a_typed_path_finds_the_folder() {
        let hits = index().search("trab/proy", 5);
        assert!(names(&hits).contains(&"Proyectos"));
    }

    #[test]
    fn nothing_matches_a_missing_word() {
        assert!(index().search("zzz", 5).is_empty());
        assert!(index().search("   ", 5).is_empty());
    }

    #[test]
    fn search_keeps_only_the_best_folders() {
        let hits = index().search("a", 2);
        assert_eq!(hits.len(), 2);
        assert!(hits[0].score >= hits[1].score);
    }

    #[test]
    fn without_a_query_recent_entries_come_first() {
        let mut recents = Recents::default();
        recents.touch(RecentKey::Command("upload_files".into()), 8);
        recents.touch(RecentKey::Folder(FileId::new("photos")), 8);
        let index = index();
        let hits = rank(&commands(), Vec::new(), Some(&index), &recents, "", 10);
        assert!(matches!(&hits[0], Hit::Folder { hit, recent: true } if hit.name == "Fotos"));
        assert_eq!(
            hits[1],
            Hit::Command {
                index: 1,
                recent: true
            }
        );
        // The rest follow, each command once.
        assert_eq!(hits.len(), 4);
        assert!(!hits[2..].iter().any(Hit::is_recent));
    }

    #[test]
    fn recent_folders_missing_from_the_cache_are_dropped() {
        let mut recents = Recents::default();
        recents.touch(RecentKey::Folder(FileId::new("gone")), 8);
        let hits = rank(&commands(), Vec::new(), Some(&index()), &recents, "", 10);
        assert_eq!(hits.len(), 3);
    }

    #[test]
    fn a_query_mixes_commands_and_folders_and_ends_with_search() {
        let folders = index().search("nueva", 5);
        let hits = rank(&commands(), folders, None, &Recents::default(), "nueva", 10);
        assert_eq!(
            hits[0],
            Hit::Command {
                index: 0,
                recent: false
            }
        );
        assert_eq!(hits.last(), Some(&Hit::SearchEverywhere("nueva".into())));
    }

    #[test]
    fn recently_used_commands_win_a_tie() {
        let commands = vec![
            Labeled::new(PaletteCommand::UploadFiles, "Subir archivos".into()),
            Labeled::new(PaletteCommand::UploadFolder, "Subir carpeta".into()),
        ];
        let mut recents = Recents::default();
        recents.touch(RecentKey::Command("upload_folder".into()), 8);
        let hits = rank(&commands, Vec::new(), None, &recents, "subir", 10);
        assert_eq!(
            hits[0],
            Hit::Command {
                index: 1,
                recent: true
            }
        );
    }

    #[test]
    fn the_limit_counts_the_search_line() {
        let hits = rank(&commands(), Vec::new(), None, &Recents::default(), "a", 2);
        assert_eq!(hits.len(), 2);
        assert!(matches!(hits[1], Hit::SearchEverywhere(_)));
    }

    #[test]
    fn recents_round_trip_and_stay_bounded() {
        let mut recents = Recents::default();
        for n in 0..5 {
            recents.touch(RecentKey::Folder(FileId::new(format!("f{n}"))), 3);
        }
        recents.touch(RecentKey::Command("new_folder".into()), 3);
        recents.touch(RecentKey::Folder(FileId::new("f4")), 3);
        let text = recents.to_text();
        assert_eq!(text, "folder:f4\ncmd:new_folder\nfolder:f3");
        assert_eq!(Recents::from_text(&text, 3), recents);
        assert_eq!(Recents::from_text("garbage\ncmd:x", 3).to_text(), "cmd:x");
    }

    #[test]
    fn command_ids_are_distinct_per_target() {
        assert_ne!(
            PaletteCommand::Theme("dark".into()).id(),
            PaletteCommand::Accent("dark".into()).id()
        );
        assert_eq!(PaletteCommand::Go(View::Trash).id(), "go:trash");
    }
}
