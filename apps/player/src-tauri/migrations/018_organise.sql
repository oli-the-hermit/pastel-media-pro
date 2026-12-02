-- A person's own labels and collections, as Pastel Studio Pro has them: a label is a plain name (matched without
-- case), a collection a named group; a film, a clip or a series can have several of each. Titles are named as in
-- `saved`: a film or a clip by one of its files ('film', 'v34'), a series by its key ('series', 'dark').

CREATE TABLE labels (
  name TEXT PRIMARY KEY COLLATE NOCASE,
  created_at INTEGER NOT NULL,
  used_at INTEGER NOT NULL                              -- when a title last took it: the pickers show the latest first
);

CREATE TABLE title_labels (
  kind TEXT NOT NULL,                                   -- film or series
  key TEXT NOT NULL,
  label TEXT NOT NULL COLLATE NOCASE REFERENCES labels(name) ON UPDATE CASCADE ON DELETE CASCADE,
  added_at INTEGER NOT NULL,
  PRIMARY KEY (kind, key, label)
);
CREATE INDEX title_labels_by_label ON title_labels(label);

CREATE TABLE collections (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE,
  pinned INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  used_at INTEGER NOT NULL
);

CREATE TABLE collection_items (
  collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,                                   -- film or series
  key TEXT NOT NULL,
  added_at INTEGER NOT NULL,
  PRIMARY KEY (collection_id, kind, key)
);

-- Ids come back to other files: the labels and collections of one that is gone go with it.
CREATE TRIGGER organise_file_gone AFTER DELETE ON files
BEGIN
  DELETE FROM title_labels WHERE kind = 'film' AND key = 'v' || old.id;
  DELETE FROM collection_items WHERE kind = 'film' AND key = 'v' || old.id;
END;
