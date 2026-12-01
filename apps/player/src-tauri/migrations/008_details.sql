-- What TMDB says about a title, kept by its TMDB number (Plan 4, Stage 1b): films that are copies of each other share
-- one answer, and another match is only another number. Trimmed (tmdb::Title), and never older than six months
-- (TMDB's terms). kind 'movie' or 'tv'; sub '' for the title, 's1' for a season; lang as it was asked ("en-US").
CREATE TABLE tmdb_docs (
  kind TEXT NOT NULL,
  id INTEGER NOT NULL,
  sub TEXT NOT NULL,
  lang TEXT NOT NULL,
  json TEXT NOT NULL,
  fetched_at INTEGER NOT NULL,
  PRIMARY KEY (kind, id, sub)
);

-- How sure a match is (0 to 100; nothing for a person's own pick), why, and whether it wants a person's look.
ALTER TABLE lookups ADD COLUMN score INTEGER;
ALTER TABLE lookups ADD COLUMN reasons TEXT;            -- a JSON list of words the window knows
ALTER TABLE lookups ADD COLUMN look INTEGER NOT NULL DEFAULT 0;
ALTER TABLE lookups ADD COLUMN seen_ok INTEGER NOT NULL DEFAULT 0;
-- When it is asked again by its number; nothing for one matched before this was kept (asked again once, last of all).
ALTER TABLE lookups ADD COLUMN refresh_at INTEGER;

-- Where a fetched picture came from ("w780/abc.jpg"): it is not fetched again while it is here.
ALTER TABLE images ADD COLUMN remote TEXT;
CREATE INDEX images_remote ON images(remote);

-- Which of TMDB's episodes a file is, when its own number says something else (a running number, a split season).
CREATE TABLE episode_map (
  file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
  season INTEGER NOT NULL,
  number INTEGER NOT NULL,
  how TEXT NOT NULL                                     -- counted, running, group
);

-- A film's lookup goes with its file: the number may be given to another file later.
CREATE TRIGGER lookups_follow_files AFTER DELETE ON files BEGIN
  DELETE FROM lookups WHERE kind = 'movie' AND key = CAST(old.id AS TEXT);
END;
DELETE FROM lookups WHERE kind = 'movie' AND key NOT IN (SELECT CAST(id AS TEXT) FROM files);
