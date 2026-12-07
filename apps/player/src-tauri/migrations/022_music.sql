-- Music details from open databases (Plan 9, Round S): what a song's tags say beyond its names, which album of
-- MusicBrainz's an album here was taken for, and what is kept of MusicBrainz's answer. Nothing is asked until the
-- person switches it on (Settings, Online), and a folder can be left out.

-- A song's own tags. The ids are the ones MusicBrainz Picard writes; an album that carries them needs no search.
ALTER TABLE tracks ADD COLUMN genre TEXT;
ALTER TABLE tracks ADD COLUMN compilation INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tracks ADD COLUMN label TEXT;
ALTER TABLE tracks ADD COLUMN mb_release TEXT;        -- "MusicBrainz Album Id": one edition of an album
ALTER TABLE tracks ADD COLUMN mb_group TEXT;          -- "MusicBrainz Release Group Id": the album itself
ALTER TABLE tracks ADD COLUMN mb_artist TEXT;         -- the album artist's id, else the song's artist's
ALTER TABLE tracks ADD COLUMN mb_recording TEXT;
ALTER TABLE tracks ADD COLUMN mb_track TEXT;
-- 1 once the columns above were read from the file: songs from before are read again once, in the background.
ALTER TABLE tracks ADD COLUMN tags_read INTEGER NOT NULL DEFAULT 0;

-- A folder whose music is never asked about (a person's own recordings).
ALTER TABLE places ADD COLUMN music_enabled INTEGER NOT NULL DEFAULT 1;

-- What was asked about music, shaped like `lookups` and apart from it, so no film's count or list changes.
-- kind 'album' (key = music_lookup::key: the album's artist and title, folded; album ids change with the library)
-- or, from a later round, 'artist'. state as in `lookups`: 'matched', 'none', 'failed', 'chosen' (the person picked
-- it), 'removed' (the person said it has no match: never asked again). external_id is MusicBrainz's id of the album
-- (its release group). edition is the one release of it whose songs are taken for this album's; edition_own = 1 when
-- the person picked that edition.
CREATE TABLE music_lookups (
  kind TEXT NOT NULL,
  key TEXT NOT NULL,
  state TEXT NOT NULL,
  external_id TEXT,
  edition TEXT,
  edition_own INTEGER NOT NULL DEFAULT 0,
  tried_at INTEGER NOT NULL,
  score INTEGER,
  reasons TEXT,                                       -- a JSON list of words the window knows
  look INTEGER NOT NULL DEFAULT 0,
  seen_ok INTEGER NOT NULL DEFAULT 0,
  refresh_at INTEGER,
  PRIMARY KEY (kind, key)
);
CREATE INDEX music_lookups_external ON music_lookups(external_id);

-- What MusicBrainz says, kept by its own id and trimmed to what the app shows (music_lookup.rs). kind 'group' (an
-- album), 'release' (one edition: label, date, its songs), 'editions' (the list of an album's editions). The facts
-- are CC0; an album's genres are under CC BY-NC-SA 3.0, credited in About. lang '' for what has no language.
CREATE TABLE music_docs (
  kind TEXT NOT NULL,
  id TEXT NOT NULL,
  lang TEXT NOT NULL DEFAULT '',
  json TEXT NOT NULL,
  fetched_at INTEGER NOT NULL,
  PRIMARY KEY (kind, id, lang)
);
