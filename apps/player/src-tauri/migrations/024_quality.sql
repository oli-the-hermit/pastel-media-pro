-- How good a copy of a song a file is, as the file itself says: when a song is in the library twice, the better
-- copy shows and plays (ux.md section 6, revision 2026-12-11; `albums.rs`). Songs from before are read once more
-- for it, in the background (`music_tags.rs`); until then a file's bitrate is worked out from its size and length.
ALTER TABLE tracks ADD COLUMN bitrate INTEGER;       -- of the audio alone, in kbit/s
ALTER TABLE tracks ADD COLUMN sample_rate INTEGER;   -- in Hz
ALTER TABLE tracks ADD COLUMN bit_depth INTEGER;     -- a lossless file's; none for MP3, AAC or Ogg
-- Apart from `tags_read`: an album whose songs wait only for this is still looked up.
ALTER TABLE tracks ADD COLUMN quality_read INTEGER NOT NULL DEFAULT 0;
