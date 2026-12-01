-- The Library page (what a person keeps, and their watchlists), which files are one title, and where a picture's faces are.

-- What was kept: 'song' and 'film' by the library's ids (t12, v34), 'album' by artist and title, 'series' by its key;
-- and 'hide', a title taken off Continue watching (it comes back when it is watched again).
CREATE TABLE saved (
  kind TEXT NOT NULL,
  key TEXT NOT NULL,
  added_at INTEGER NOT NULL,
  PRIMARY KEY (kind, key)
);

CREATE TABLE watchlists (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE watchlist_items (
  watchlist_id INTEGER NOT NULL REFERENCES watchlists(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  kind TEXT NOT NULL,                                   -- film or series
  key TEXT NOT NULL,                                    -- as in saved
  PRIMARY KEY (watchlist_id, kind, key)
);

-- A file the person moved to a title of its own, or put with another's: files of the same title are its versions.
-- And what they call it among those.
CREATE TABLE file_titles (
  file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
  title TEXT,
  label TEXT
);

-- Ids come back to other files: what was kept of one that is gone goes with it.
CREATE TRIGGER saved_file_gone AFTER DELETE ON files
BEGIN
  DELETE FROM saved WHERE key IN ('v' || old.id, 't' || old.id);
  DELETE FROM watchlist_items WHERE kind = 'film' AND key = 'v' || old.id;
END;

-- What of a picture must stay in view (faces), 0 to 1 from its top left; nothing when there is nothing to tell.
CREATE TABLE image_focus (
  hash TEXT PRIMARY KEY,
  x REAL,
  y REAL
);
