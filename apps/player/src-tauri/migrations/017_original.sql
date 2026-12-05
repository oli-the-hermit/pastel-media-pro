-- What the search also finds a title by: its name where it was made ("Sen to Chihiro no Kamikakushi"), kept beside
-- its other facts (title_facts), out of TMDB's answers. TMDB's answer holds none when it is the title's own name.
ALTER TABLE title_facts ADD COLUMN original_title TEXT;

UPDATE title_facts SET original_title = (
  SELECT json_extract(d.json, '$.originalTitle')
  FROM tmdb_docs d WHERE d.kind = title_facts.kind AND d.id = title_facts.id AND d.sub = '' AND json_valid(d.json)
);

DROP TRIGGER title_facts_kept;
CREATE TRIGGER title_facts_kept AFTER INSERT ON tmdb_docs WHEN new.sub = '' AND new.kind IN ('movie', 'tv') AND json_valid(new.json)
BEGIN
  INSERT OR REPLACE INTO title_facts(kind, id, genres, language, certification, collection, collection_name, original_title)
    VALUES (new.kind, new.id, json_extract(new.json, '$.genreIds'), json_extract(new.json, '$.originalLanguage'),
            json_extract(new.json, '$.certification'), json_extract(new.json, '$.collection[0]'), json_extract(new.json, '$.collection[1]'),
            json_extract(new.json, '$.originalTitle'));
END;
