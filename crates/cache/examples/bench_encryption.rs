//! Compares the plain and the encrypted cache on a large generated account.
//!
//! ```text
//! cargo run -p nimbo-cache --release --example bench_encryption [-- --runs 15]
//! ```
//!
//! The account has 60 000 folders and 50 000 files (10 000 of them in one
//! folder, about 4 % in groups of duplicates). The generator is deterministic.
//! Every query runs `--runs` times; the table shows the median in milliseconds.
//! Work is done in a temporary directory that is removed at the end.

use std::path::Path;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use nimbo_cache::{CacheDb, ListOptions, encrypt_in_place};
use nimbo_core::{
    FOLDER_MIME, FileEntry, FileFilter, FileId, SortDirection, SortKey, SortOrder, View,
};
use nimbo_vault::AccountKey;

const FOLDERS: usize = 60_000;
const FILES: usize = 50_000;
const BIG_FOLDER_FILES: usize = 10_000;
const TOP_LEVEL: usize = 200;
const BATCH: usize = 1_000;
const DEFAULT_RUNS: usize = 15;

const WORDS: [&str; 16] = [
    "report", "invoice", "holiday", "budget", "photo", "draft", "notes", "contract", "backup",
    "slides", "scan", "recipe", "project", "archive", "meeting", "travel",
];
const EXTENSIONS: [(&str, &str); 5] = [
    ("pdf", "application/pdf"),
    ("jpg", "image/jpeg"),
    ("txt", "text/plain"),
    ("mp4", "video/mp4"),
    ("zip", "application/zip"),
];

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// A named query run against a database.
type Query<'a> = (&'a str, Box<dyn Fn(&CacheDb) -> Result + 'a>);

fn main() -> Result {
    let runs = std::env::args()
        .skip_while(|arg| arg != "--runs")
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_RUNS);

    let dir = tempfile::tempdir()?;
    let key = AccountKey::generate()?;
    let plain_path = dir.path().join("plain.db");
    let sealed_path = dir.path().join("sealed.db");

    let entries = generate();
    println!(
        "{} folders + {} files = {} rows\n",
        FOLDERS,
        FILES,
        entries.len()
    );

    let plain_build = populate(&plain_path, None, &entries)?;
    let sealed_build = populate(&sealed_path, Some(&key), &entries)?;

    // Conversion of an existing plain database, as when the lock is enabled.
    let convert_path = dir.path().join("convert.db");
    std::fs::copy(&plain_path, &convert_path)?;
    let started = Instant::now();
    encrypt_in_place(&convert_path, &key, |_| {})?;
    let convert = started.elapsed();

    println!(
        "{:<28}{:>10}{:>12}{:>9}",
        "operation", "plain ms", "encrypted ms", "ratio"
    );
    row("bulk insert (110k rows)", plain_build, sealed_build);

    let plain_open = measure(runs, || Ok(CacheDb::open(&plain_path).map(drop)?))?;
    let sealed_open = measure(runs, || {
        Ok(CacheDb::open_with_key(&sealed_path, Some(&key)).map(drop)?)
    })?;
    row("open + migrate", plain_open, sealed_open);

    let plain = CacheDb::open(&plain_path)?;
    let sealed = CacheDb::open_with_key(&sealed_path, Some(&key))?;
    let big = View::Folder(FileId::new("big"));
    let by_name = ListOptions {
        sort: SortOrder::new(SortKey::Name, SortDirection::Ascending),
        ..ListOptions::default()
    };
    let by_name = &by_name;
    let sort = by_name.sort;

    let queries: Vec<Query<'_>> = vec![
        (
            "list 10k-file folder",
            Box::new(|db| db.list(&big, by_name).map(drop).map_err(Into::into)),
        ),
        (
            "list a folder of 300 folders",
            Box::new(|db| {
                db.list(&View::Folder(FileId::new("top-7")), by_name)
                    .map(drop)
                    .map_err(Into::into)
            }),
        ),
        (
            "search name (common word)",
            Box::new(move |db| {
                db.search_all("report", FileFilter::All, sort)
                    .map(drop)
                    .map_err(Into::into)
            }),
        ),
        (
            "search name (rare word)",
            Box::new(move |db| {
                db.search_all("travel 49999", FileFilter::All, sort)
                    .map(drop)
                    .map_err(Into::into)
            }),
        ),
        (
            "all folders (path search)",
            Box::new(|db| db.folder_rows().map(drop).map_err(Into::into)),
        ),
        (
            "largest 100 files",
            Box::new(|db| db.largest_files(100).map(drop).map_err(Into::into)),
        ),
        (
            "duplicate groups (50)",
            Box::new(|db| db.duplicate_groups(50).map(drop).map_err(Into::into)),
        ),
        (
            "filter counts, big folder",
            Box::new(|db| {
                db.filter_counts(&big, &ListOptions::default())
                    .map(drop)
                    .map_err(Into::into)
            }),
        ),
        (
            "storage by kind",
            Box::new(|db| db.storage_by_kind().map(drop).map_err(Into::into)),
        ),
    ];
    for (name, query) in &queries {
        let plain_time = measure(runs, || query(&plain))?;
        let sealed_time = measure(runs, || query(&sealed))?;
        row(name, plain_time, sealed_time);
    }

    // A fresh connection has an empty page cache: this is what the first query
    // after opening an account, or after a sync wrote to the file, costs.
    println!("\ncold start (new connection, empty page cache)");
    let cold: [Query<'_>; 3] = [
        (
            "open + all folders",
            Box::new(|db| db.folder_rows().map(drop).map_err(Into::into)),
        ),
        (
            "open + duplicate groups",
            Box::new(|db| db.duplicate_groups(50).map(drop).map_err(Into::into)),
        ),
        (
            "open + list 10k-file folder",
            Box::new(|db| db.list(&big, by_name).map(drop).map_err(Into::into)),
        ),
    ];
    for (name, query) in &cold {
        let plain_time = measure(runs, || query(&CacheDb::open(&plain_path)?))?;
        let sealed_time = measure(runs, || {
            query(&CacheDb::open_with_key(&sealed_path, Some(&key))?)
        })?;
        row(name, plain_time, sealed_time);
    }

    println!(
        "\nencrypt_in_place of the plain file: {:.0} ms ({} -> {} bytes)",
        convert.as_secs_f64() * 1e3,
        size(&plain_path),
        size(&convert_path)
    );
    Ok(())
}

fn size(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |meta| meta.len())
}

fn row(name: &str, plain: Duration, sealed: Duration) {
    let (plain_ms, sealed_ms) = (plain.as_secs_f64() * 1e3, sealed.as_secs_f64() * 1e3);
    let ratio = if plain_ms > 0.0 {
        sealed_ms / plain_ms
    } else {
        0.0
    };
    println!("{name:<28}{plain_ms:>10.1}{sealed_ms:>12.1}{ratio:>8.2}x");
}

/// Median wall time of `runs` calls of `f`, after one warm-up call.
fn measure(runs: usize, mut f: impl FnMut() -> Result) -> Result<Duration> {
    f()?;
    let mut times = Vec::with_capacity(runs);
    for _ in 0..runs {
        let started = Instant::now();
        f()?;
        times.push(started.elapsed());
    }
    times.sort();
    Ok(times[times.len() / 2])
}

fn populate(path: &Path, key: Option<&AccountKey>, entries: &[FileEntry]) -> Result<Duration> {
    let started = Instant::now();
    let db = CacheDb::open_with_key(path, key)?;
    db.set_state("root_id", "root")?;
    for batch in entries.chunks(BATCH) {
        db.upsert_files(batch)?;
    }
    Ok(started.elapsed())
}

/// A deterministic tree: `root > top-N > sub-N-M` folders, files spread over
/// them, one folder with many files and a few groups of duplicates.
fn generate() -> Vec<FileEntry> {
    let mut entries = Vec::with_capacity(FOLDERS + FILES + 2);
    let when = |n: usize| Timestamp::from_second(1_600_000_000 + (n as i64 * 997) % 90_000_000);

    let mut folder = |id: String, name: String, parent: &str| {
        let mut entry = FileEntry::new(id, name, FOLDER_MIME);
        entry.parent_id = Some(FileId::new(parent));
        entry.owned_by_me = true;
        if let Ok(time) = when(entries.len()) {
            entry.modified_time = time;
        }
        entries.push(entry);
    };
    for top in 0..TOP_LEVEL {
        folder(
            format!("top-{top}"),
            format!("{} {top}", WORDS[top % 16]),
            "root",
        );
    }
    let per_top = (FOLDERS - TOP_LEVEL).div_ceil(TOP_LEVEL);
    let mut made = TOP_LEVEL;
    'outer: for top in 0..TOP_LEVEL {
        for sub in 0..per_top {
            if made >= FOLDERS - 1 {
                break 'outer;
            }
            folder(
                format!("sub-{top}-{sub}"),
                format!("{} {top}-{sub}", WORDS[(top + sub) % 16]),
                &format!("top-{top}"),
            );
            made += 1;
        }
    }
    folder("big".into(), "Big folder".into(), "root");

    for n in 0..FILES {
        let (extension, mime) = EXTENSIONS[n % 5];
        let name = format!("{} {} {n}.{extension}", WORDS[n % 16], WORDS[(n / 16) % 16]);
        let mut entry = FileEntry::new(format!("file-{n}"), name, mime);
        let parent = if n < BIG_FOLDER_FILES {
            "big".to_owned()
        } else {
            format!("sub-{}-{}", n % TOP_LEVEL, n % 7)
        };
        entry.parent_id = Some(FileId::new(parent));
        let size = 1_000 + (n as u64 * 7_919) % 5_000_000;
        // About 4 % of the files are copies of one of 200 originals.
        let duplicate = n % 25 == 0;
        entry.size = Some(if duplicate {
            10_000 + (n as u64 % 200)
        } else {
            size
        });
        entry.md5 = Some(if duplicate {
            format!("dup{:029}", n % 200)
        } else {
            format!("md5{n:029}")
        });
        entry.owned_by_me = true;
        if let Ok(time) = when(n) {
            entry.modified_time = time;
        }
        entries.push(entry);
    }
    entries
}
