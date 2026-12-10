//! Writes a cache database for running the app without a Google account.
//!
//! ```text
//! cargo run -p nimbo --example make_fixture -- target/fixture/cache.db
//! NIMBO_FIXTURE_DB=target/fixture/cache.db cargo run -p nimbo
//! ```
//!
//! The tree follows the design mockup (My Drive > Proyectos > Juegos) and
//! adds a folder, "Archivo grande", with 50 000 files to check scrolling.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use jiff::{Span, Timestamp, Zoned};
use nimbo_cache::{CacheDb, state_keys};
use nimbo_core::{FOLDER_MIME, FileEntry, FileId};

const ROOT: &str = "root-folder";
const BIG_FOLDER_FILES: usize = 50_000;
const BATCH: usize = 5_000;
const MB: u64 = 1 << 20;
const GB: u64 = 1 << 30;

struct Clock {
    now: Zoned,
}

impl Clock {
    /// Today at `hour:minute` local time.
    fn today(&self, hour: i8, minute: i8) -> Result<Timestamp> {
        let moment = self
            .now
            .with()
            .hour(hour)
            .minute(minute)
            .second(0)
            .build()?;
        Ok(moment.timestamp())
    }

    fn days_ago(&self, days: i64, hour: i8) -> Result<Timestamp> {
        let moment = self
            .now
            .checked_sub(Span::new().days(days))?
            .with()
            .hour(hour)
            .minute(0)
            .second(0)
            .build()?;
        Ok(moment.timestamp())
    }
}

fn folder(id: &str, name: &str, parent: &str, modified: Timestamp) -> FileEntry {
    let mut entry = FileEntry::new(id, name, FOLDER_MIME);
    entry.parent_id = Some(FileId::new(parent));
    entry.modified_time = modified;
    entry.owned_by_me = true;
    entry.owner_name = Some("Jhon D.".to_owned());
    entry
}

fn file(
    id: &str,
    name: &str,
    mime: &str,
    parent: &str,
    size: u64,
    modified: Timestamp,
) -> FileEntry {
    let mut entry = FileEntry::new(id, name, mime);
    entry.parent_id = Some(FileId::new(parent));
    entry.size = Some(size);
    entry.modified_time = modified;
    entry.owned_by_me = true;
    entry.owner_name = Some("Jhon D.".to_owned());
    entry.md5 = Some(format!(
        "{:08x}c41d8cd98f00b204e9800998ecf8427e",
        size as u32
    ));
    entry.web_view_link = Some(format!("https://drive.google.com/file/d/{id}/view"));
    entry
}

fn mockup_entries(clock: &Clock) -> Result<Vec<FileEntry>> {
    let mut entries = vec![
        folder("assets", "Assets", ROOT, clock.today(10, 24)?),
        folder("builds", "Builds", ROOT, clock.days_ago(1, 21)?),
        folder("projects", "Proyectos", ROOT, clock.days_ago(3, 9)?),
        folder("games", "Juegos", "projects", clock.today(10, 24)?),
        folder(
            "portfolio",
            "Portafolio",
            "projects",
            clock.days_ago(9, 17)?,
        ),
        folder("backups", "Respaldos VPS", ROOT, clock.days_ago(30, 3)?),
        folder("big", "Archivo grande", ROOT, clock.days_ago(2, 12)?),
        folder("types", "Muestrario", ROOT, clock.days_ago(1, 9)?),
        folder("g-assets", "Assets", "games", clock.today(10, 24)?),
        folder("g-builds", "Builds", "games", clock.days_ago(1, 21)?),
        folder(
            "g-shared",
            "Compartido con Sofi",
            "games",
            clock.days_ago(8, 15)?,
        ),
    ];
    let files = [
        (
            "gameplay-demo.mp4",
            "video/mp4",
            2_458 * MB,
            clock.today(19, 41)?,
        ),
        (
            "build-final.zip",
            "application/zip",
            4_300 * MB,
            clock.today(19, 40)?,
        ),
        (
            "portada-steam.png",
            "image/png",
            3 * MB + MB / 10,
            clock.today(19, 38)?,
        ),
        (
            "server-backup.tar.gz",
            "application/gzip",
            13_000 * MB,
            clock.today(18, 2)?,
        ),
        (
            "trailer-v3.mov",
            "video/quicktime",
            1_100 * MB,
            clock.days_ago(5, 14)?,
        ),
        (
            "soundtrack.flac",
            "audio/flac",
            486 * MB,
            clock.days_ago(12, 20)?,
        ),
        (
            "GDD roguelite.pdf",
            "application/pdf",
            1_800 * 1024,
            clock.days_ago(20, 11)?,
        ),
        (
            "notas-diseño.md",
            "text/markdown",
            12 * 1024,
            clock.days_ago(21, 8)?,
        ),
    ];
    for (index, (name, mime, size, modified)) in files.into_iter().enumerate() {
        let mut entry = file(
            &format!("games-{index}"),
            name,
            mime,
            "games",
            size,
            modified,
        );
        entry.viewed_by_me_time = Some(modified);
        entry.starred = index == 0;
        entries.push(entry);
    }
    let mut roadmap = file(
        "doc-1",
        "Plan de lanzamiento",
        "application/vnd.google-apps.document",
        "projects",
        0,
        clock.days_ago(4, 16)?,
    );
    roadmap.size = None;
    roadmap.md5 = None;
    entries.push(roadmap);
    let mut shared = file(
        "shared-1",
        "Presupuesto compartido.pdf",
        "application/pdf",
        "g-shared",
        GB / 50,
        clock.days_ago(15, 10)?,
    );
    shared.shared = true;
    shared.owned_by_me = false;
    shared.owner_name = Some("Sofía R.".to_owned());
    entries.push(shared);
    let mut trashed = file(
        "trash-1",
        "borrador-viejo.txt",
        "text/plain",
        "games",
        4 * 1024,
        clock.days_ago(40, 9)?,
    );
    trashed.trashed = true;
    entries.push(trashed);
    entries.extend(type_samples(clock)?);
    Ok(entries)
}

/// 50 000 files with a spread of types, sizes and dates.
fn big_folder(clock: &Clock) -> Result<Vec<FileEntry>> {
    const KINDS: [(&str, &str, &str); 8] = [
        ("Render", "png", "image/png"),
        ("Clip", "mp4", "video/mp4"),
        ("Informe", "pdf", "application/pdf"),
        ("Respaldo", "zip", "application/zip"),
        ("Pista", "mp3", "audio/mpeg"),
        ("Notas", "txt", "text/plain"),
        ("Captura", "jpg", "image/jpeg"),
        ("Datos", "csv", "text/csv"),
    ];
    let base = clock.now.timestamp();
    (0..BIG_FOLDER_FILES)
        .map(|index| {
            let (stem, extension, mime) = KINDS[index % KINDS.len()];
            let age = Span::new().minutes(i64::try_from(index)? * 7);
            let modified = base.checked_sub(age)?;
            let size = (index as u64 * 7_919) % (900 * MB) + 1024;
            Ok(file(
                &format!("big-{index}"),
                &format!("{stem} {index:05}.{extension}"),
                mime,
                "big",
                size,
                modified,
            ))
        })
        .collect()
}

/// Copies of files from the mockup in other folders, for the free-up-space
/// view. The checksum follows the size here, so equal sizes are duplicates.
fn duplicate_entries(clock: &Clock) -> Result<Vec<FileEntry>> {
    let copies = [
        (
            "dup-0",
            "gameplay-demo (copia).mp4",
            "video/mp4",
            "backups",
            2_458 * MB,
            clock.days_ago(6, 22)?,
        ),
        (
            "dup-1",
            "gameplay-demo-viejo.mp4",
            "video/mp4",
            "g-builds",
            2_458 * MB,
            clock.days_ago(30, 9)?,
        ),
        (
            "dup-2",
            "build-final (1).zip",
            "application/zip",
            "builds",
            4_300 * MB,
            clock.days_ago(2, 18)?,
        ),
        (
            "dup-3",
            "soundtrack.flac",
            "audio/flac",
            "backups",
            486 * MB,
            clock.days_ago(40, 20)?,
        ),
        (
            "dup-4",
            "soundtrack (copia).flac",
            "audio/flac",
            "portfolio",
            486 * MB,
            clock.days_ago(9, 10)?,
        ),
        (
            "dup-5",
            "portada-steam copia.png",
            "image/png",
            "assets",
            3 * MB + MB / 10,
            clock.days_ago(14, 12)?,
        ),
        (
            "dup-6",
            "GDD roguelite (1).pdf",
            "application/pdf",
            "portfolio",
            1_800 * 1024,
            clock.days_ago(18, 16)?,
        ),
    ];
    Ok(copies
        .into_iter()
        .map(|(id, name, mime, parent, size, modified)| {
            file(id, name, mime, parent, size, modified)
        })
        .collect())
}

fn main() -> Result<()> {
    let path: PathBuf = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/fixture/cache.db"), PathBuf::from);
    for suffix in ["", "-wal", "-shm"] {
        let mut name = path.clone().into_os_string();
        name.push(suffix);
        // A missing file is the normal case on a first run.
        let _ = std::fs::remove_file(name);
    }
    let db = CacheDb::open(&path).context("could not create the cache")?;
    let clock = Clock { now: Zoned::now() };

    db.set_state(state_keys::ROOT_ID, ROOT)?;
    db.upsert_files(&mockup_entries(&clock)?)?;
    db.upsert_files(&duplicate_entries(&clock)?)?;
    for batch in big_folder(&clock)?.chunks(BATCH) {
        db.upsert_files(batch)?;
    }
    db.finish_initial_sync("fixture-token")?;
    println!(
        "wrote {} ({} files in the big folder)",
        path.display(),
        BIG_FOLDER_FILES
    );
    Ok(())
}

/// One file per icon type, a shared folder and shortcuts, in "Muestrario".
fn type_samples(clock: &Clock) -> Result<Vec<FileEntry>> {
    const OCTET: &str = "application/octet-stream";
    const SAMPLES: [(&str, &str); 22] = [
        ("Archivo comprimido.zip", "application/zip"),
        ("Entrevista.mp4", "video/mp4"),
        ("Banda sonora.mp3", "audio/mpeg"),
        ("Fotografía.jpg", "image/jpeg"),
        ("Contrato.pdf", "application/pdf"),
        ("Informe.docx", OCTET),
        (
            "Plan de lanzamiento",
            "application/vnd.google-apps.document",
        ),
        ("Notas.md", "text/markdown"),
        ("Presupuesto.xlsx", OCTET),
        ("Ventas", "application/vnd.google-apps.spreadsheet"),
        ("Pitch.pptx", OCTET),
        ("Presentación", "application/vnd.google-apps.presentation"),
        ("main.rs", OCTET),
        ("config.toml", OCTET),
        ("Instalador.exe", "application/x-msdownload"),
        ("Geist-Regular.ttf", "font/ttf"),
        ("Portada.psd", OCTET),
        ("Prototipo.fig", OCTET),
        ("Escena.blend", OCTET),
        ("Datos.bin", OCTET),
        ("Dibujo", "application/vnd.google-apps.drawing"),
        ("Formulario", "application/vnd.google-apps.form"),
    ];
    let modified = clock.days_ago(2, 11)?;
    let mut entries: Vec<FileEntry> = SAMPLES
        .into_iter()
        .enumerate()
        .map(|(index, (name, mime))| {
            file(
                &format!("type-{index}"),
                name,
                mime,
                "types",
                (index as u64 + 1) * 317 * 1024,
                modified,
            )
        })
        .collect();
    let mut shared = folder("type-shared", "Carpeta compartida", "types", modified);
    shared.shared = true;
    entries.push(shared);
    for (index, (name, mime)) in [
        ("Acceso directo a Contrato", "application/pdf"),
        (
            "Acceso directo a Ventas",
            "application/vnd.google-apps.spreadsheet",
        ),
        ("Acceso directo a Assets", FOLDER_MIME),
    ]
    .into_iter()
    .enumerate()
    {
        let mut shortcut = file(
            &format!("type-link-{index}"),
            name,
            "application/vnd.google-apps.shortcut",
            "types",
            0,
            modified,
        );
        shortcut.size = None;
        shortcut.md5 = None;
        shortcut.shortcut_target_id = Some(FileId::new(format!("target-{index}")));
        shortcut.shortcut_target_mime = Some(mime.to_owned());
        entries.push(shortcut);
    }
    Ok(entries)
}
