-- Hiding: titles a person does not want seen while someone else looks at the screen. A label can be hidden (every
-- title that carries it goes with it, and its name too), and a title can be "NSFW": by itself, from what TMDB says of
-- it (its "adult" mark, kept here from now on, or its age rating), or because the person said so.

ALTER TABLE labels ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;

-- What the person said of a title themselves; it is over what the app finds by itself, both ways.
-- kind: film (a film or a clip, by one of its files: 'v34'), series (by its key) or episode (by its file: 'v35').
CREATE TABLE nsfw_marks (
  kind TEXT NOT NULL,
  key TEXT NOT NULL,
  nsfw INTEGER NOT NULL,
  marked_at INTEGER NOT NULL,
  PRIMARY KEY (kind, key)
);

-- Ids come back to other files: the mark of one that is gone goes with it.
CREATE TRIGGER nsfw_file_gone AFTER DELETE ON files
BEGIN
  DELETE FROM nsfw_marks WHERE kind IN ('film', 'episode') AND key = 'v' || old.id;
END;

-- TMDB's "adult" mark, beside a title's other facts. Answers kept before this have none: a title takes it the next
-- time it is asked about.
ALTER TABLE title_facts ADD COLUMN adult INTEGER;

UPDATE title_facts SET adult = (
  SELECT json_extract(d.json, '$.adult')
  FROM tmdb_docs d WHERE d.kind = title_facts.kind AND d.id = title_facts.id AND d.sub = '' AND json_valid(d.json)
);

DROP TRIGGER title_facts_kept;
CREATE TRIGGER title_facts_kept AFTER INSERT ON tmdb_docs WHEN new.sub = '' AND new.kind IN ('movie', 'tv') AND json_valid(new.json)
BEGIN
  INSERT OR REPLACE INTO title_facts(kind, id, genres, language, certification, collection, collection_name, original_title, adult)
    VALUES (new.kind, new.id, json_extract(new.json, '$.genreIds'), json_extract(new.json, '$.originalLanguage'),
            json_extract(new.json, '$.certification'), json_extract(new.json, '$.collection[0]'), json_extract(new.json, '$.collection[1]'),
            json_extract(new.json, '$.originalTitle'), json_extract(new.json, '$.adult'));
END;
