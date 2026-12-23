-- What a person wrote themselves about their music (Edit details of an album, a song and an artist). As in
-- `file_edits`, each row is one field of theirs: nothing read from a file or found online replaces it, and deleting
-- the row is "Use automatic". A song's own are in `file_edits` itself, on each of its files: song_title, song_artist,
-- song_album, song_album_artist, song_number, song_disc, song_year.

-- An album's, by its artist and title as its files give them (`music_groups::raw_key`), so a file that is added
-- later with the same tags has them too. An album that was made of several has the same rows for each.
-- field: title, artist, year, genre, label, disc.
CREATE TABLE album_edits (
  key TEXT NOT NULL,
  field TEXT NOT NULL,
  value TEXT NOT NULL,
  edited_at INTEGER NOT NULL,
  PRIMARY KEY (key, field)
);

-- An artist's name, wherever it stands: key is the name as it was, folded; `was` is how it was written.
CREATE TABLE artist_edits (
  key TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  was TEXT NOT NULL,
  edited_at INTEGER NOT NULL
);
