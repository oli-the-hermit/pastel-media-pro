-- Pictures fetched only for what is opened (Plan 4, Stage 1b, second half): a title's logo and its large backdrop, a
-- person's face. kind 'movie', 'tv' or 'person', with its TMDB number; hash is images.hash.
CREATE TABLE art (
  kind TEXT NOT NULL,
  id INTEGER NOT NULL,
  role TEXT NOT NULL,                                   -- logo, backdrop, face
  hash TEXT NOT NULL,
  tone TEXT,                                            -- a logo's: light, dark or mixed
  PRIMARY KEY (kind, id, role)
);

-- What is in a video's file, read once in the background (details.rs). json is nothing for a file that can't be read.
CREATE TABLE file_tech (
  file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
  mtime INTEGER NOT NULL,
  version INTEGER NOT NULL,
  hdr TEXT,                                             -- HDR10, HLG
  channels TEXT,                                        -- the most of its audio: 5.1
  codec TEXT,
  audio TEXT,                                           -- languages, "eng,jpn"
  subtitles TEXT,
  json TEXT
);

-- Pictures are kept sharper from here on: each matched title is asked once more, behind everything else.
UPDATE lookups SET refresh_at = NULL WHERE state IN ('matched', 'chosen');
