-- What titles are grouped by, out of TMDB's answers (tmdb_docs), in a table of its own: an answer is long, and every
-- reading of the library needs only this much of it. Kept up by the triggers.
CREATE TABLE title_facts (
  kind TEXT NOT NULL,                                   -- movie or tv
  id INTEGER NOT NULL,                                  -- TMDB's number
  genres TEXT,                                          -- genres' numbers, as JSON
  language TEXT,                                        -- the one it was made in
  PRIMARY KEY (kind, id)
);

INSERT INTO title_facts(kind, id, genres, language)
  SELECT kind, id, json_extract(json, '$.genreIds'), json_extract(json, '$.originalLanguage')
  FROM tmdb_docs WHERE sub = '' AND kind IN ('movie', 'tv') AND json_valid(json);

CREATE TRIGGER title_facts_kept AFTER INSERT ON tmdb_docs WHEN new.sub = '' AND new.kind IN ('movie', 'tv') AND json_valid(new.json)
BEGIN
  INSERT OR REPLACE INTO title_facts(kind, id, genres, language)
    VALUES (new.kind, new.id, json_extract(new.json, '$.genreIds'), json_extract(new.json, '$.originalLanguage'));
END;

CREATE TRIGGER title_facts_gone AFTER DELETE ON tmdb_docs WHEN old.sub = ''
BEGIN
  DELETE FROM title_facts WHERE kind = old.kind AND id = old.id;
END;
