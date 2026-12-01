-- What a person wrote or picked themselves for a title (Edit details, Choose pictures). Each row is one field of
-- theirs: nothing found online or read from a file replaces it, and deleting the row is "Use automatic".
--
-- field: title, original_title, year, tagline, overview, certification, categories (a JSON list of keys),
--        poster, backdrop, logo (value is a picture's hash); an episode's: episode_name, episode_overview, still.
-- source, for a picture: where it came from ("tmdb:/abc.jpg", "frame:35", "own"), so one that was let go can be
--        fetched again. tone, for a logo: light, dark or mixed.

-- A film's or an episode's, by file. A film with several files has the same rows on each of them.
CREATE TABLE file_edits (
  file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
  field TEXT NOT NULL,
  value TEXT,
  source TEXT,
  tone TEXT,
  edited_at INTEGER NOT NULL,
  PRIMARY KEY (file_id, field)
);

-- A series', by its key. The key is read from its files' names and can change (a renamed folder): `anchor` is one
-- of its episodes, by which the rows find their series again, and without which they go.
CREATE TABLE series_edits (
  key TEXT NOT NULL,
  field TEXT NOT NULL,
  value TEXT,
  source TEXT,
  tone TEXT,
  edited_at INTEGER NOT NULL,
  anchor INTEGER REFERENCES files(id) ON DELETE SET NULL,
  PRIMARY KEY (key, field)
);
CREATE INDEX series_edits_anchor ON series_edits(anchor);

-- What a person wrote about a series until now (`shows`, source "user") is the first of these.
INSERT INTO series_edits(key, field, value, edited_at)
  SELECT key, 'title', title, COALESCE(fetched_at, 0) FROM shows WHERE source = 'user' AND title IS NOT NULL AND title <> '';
INSERT INTO series_edits(key, field, value, edited_at)
  SELECT key, 'year', CAST(year AS TEXT), COALESCE(fetched_at, 0) FROM shows WHERE source = 'user' AND year IS NOT NULL;
INSERT INTO series_edits(key, field, value, edited_at)
  SELECT key, 'overview', overview, COALESCE(fetched_at, 0) FROM shows WHERE source = 'user' AND overview IS NOT NULL AND overview <> '';
DELETE FROM shows WHERE source = 'user';
