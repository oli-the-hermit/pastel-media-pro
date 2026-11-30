-- What a person chose to hear and read (Plan 4, Stage 3): for a film by its file, for a series for all its episodes.
-- audio and subtitles are JSON: {"language", "title", "index"}, or "off"; nothing was chosen when they are NULL.
CREATE TABLE file_choices (
  file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
  audio TEXT,
  subtitles TEXT
);

CREATE TABLE series_choices (
  key TEXT PRIMARY KEY,
  audio TEXT,
  subtitles TEXT
);
