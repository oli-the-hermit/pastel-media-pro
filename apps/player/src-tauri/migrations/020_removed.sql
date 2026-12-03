-- Remove from the library: the app forgets a file and never touches it. The row stays, with all that hangs on it
-- (what it was matched as, what was watched of it, its labels, the person's own words), so the file can be brought
-- back as it was, and a check for changes does not add it again: it is still a file the library knows.
-- NULL: in the library. Otherwise when it was removed.
ALTER TABLE files ADD COLUMN removed_at INTEGER;
CREATE INDEX files_removed ON files(removed_at) WHERE removed_at IS NOT NULL;
