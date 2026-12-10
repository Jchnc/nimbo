-- The "free up space" listings read what the account owns and has not
-- trashed, by size and by checksum. Partial indexes keep them small and let
-- both queries avoid scanning the whole table.
CREATE INDEX idx_files_owned_size
    ON files (size DESC)
    WHERE owned_by_me = 1 AND trashed = 0 AND size IS NOT NULL;

CREATE INDEX idx_files_owned_md5
    ON files (md5, size)
    WHERE owned_by_me = 1 AND trashed = 0 AND md5 IS NOT NULL AND size IS NOT NULL;
