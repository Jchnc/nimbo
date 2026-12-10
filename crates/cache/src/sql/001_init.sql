CREATE TABLE files (
    id                   TEXT PRIMARY KEY NOT NULL,
    name                 TEXT NOT NULL,
    mime_type            TEXT NOT NULL,
    parent_id            TEXT,
    size                 INTEGER,
    md5                  TEXT,
    modified_time        INTEGER NOT NULL,
    viewed_by_me_time    INTEGER,
    owner_name           TEXT,
    owner_email          TEXT,
    starred              INTEGER NOT NULL DEFAULT 0,
    trashed              INTEGER NOT NULL DEFAULT 0,
    shared               INTEGER NOT NULL DEFAULT 0,
    owned_by_me          INTEGER NOT NULL DEFAULT 0,
    shortcut_target_id   TEXT,
    shortcut_target_mime TEXT,
    icon_kind            TEXT NOT NULL,
    thumbnail_link       TEXT,
    web_view_link        TEXT
);

CREATE INDEX idx_files_parent   ON files (parent_id);
CREATE INDEX idx_files_name     ON files (name COLLATE NOCASE);
CREATE INDEX idx_files_modified ON files (modified_time);
CREATE INDEX idx_files_viewed   ON files (viewed_by_me_time) WHERE viewed_by_me_time IS NOT NULL;
CREATE INDEX idx_files_starred  ON files (starred) WHERE starred = 1;
CREATE INDEX idx_files_trashed  ON files (trashed) WHERE trashed = 1;
CREATE INDEX idx_files_shared   ON files (shared) WHERE shared = 1;

CREATE TABLE sync_state (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) WITHOUT ROWID;

CREATE TABLE transfers (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    kind             TEXT NOT NULL,
    local_path       TEXT NOT NULL,
    remote_parent_id TEXT,
    remote_file_id   TEXT,
    name             TEXT NOT NULL,
    total_bytes      INTEGER,
    done_bytes       INTEGER NOT NULL DEFAULT 0,
    session_uri      TEXT,
    status           TEXT NOT NULL,
    error            TEXT,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL
);

CREATE INDEX idx_transfers_status ON transfers (status);
