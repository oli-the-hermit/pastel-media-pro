-- Clips: what kind a clip is when the person said so, what yt-dlp wrote beside a video it downloaded, and which
-- files are a film's extras.

-- The person's own kind for a clip: music, web, home or short. The app's own guess is never kept.
ALTER TABLE overrides ADD COLUMN clip_kind TEXT;

-- From `<name>.info.json` beside a video (yt-dlp). A row with nothing in it: the file is there and says nothing
-- that could be read, so it is not read again at every rescan.
CREATE TABLE clip_details (
  file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
  channel TEXT,
  uploaded TEXT,                                        -- 2024-03-09
  url TEXT,
  site TEXT,                                            -- Youtube, Vimeo
  artist TEXT,
  track TEXT,
  categories TEXT                                       -- "Music, Entertainment"
);

-- What the person said of an extra: the film it is of (by one of that film's files), or, with no host, that the
-- file is not an extra. A file with no row is an extra when its name or its folder says so and one film is its own.
CREATE TABLE extras (
  file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
  host INTEGER REFERENCES files(id) ON DELETE CASCADE
);
