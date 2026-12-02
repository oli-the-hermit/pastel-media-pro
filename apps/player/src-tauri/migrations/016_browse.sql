-- What the shelves filter by and what a collection's page lists: a title's age rating and the collection a film is
-- of, kept beside its genres (title_facts), out of TMDB's answers.
ALTER TABLE title_facts ADD COLUMN certification TEXT;
ALTER TABLE title_facts ADD COLUMN collection INTEGER;     -- TMDB's number of it
ALTER TABLE title_facts ADD COLUMN collection_name TEXT;

UPDATE title_facts SET (certification, collection, collection_name) = (
  SELECT json_extract(d.json, '$.certification'), json_extract(d.json, '$.collection[0]'), json_extract(d.json, '$.collection[1]')
  FROM tmdb_docs d WHERE d.kind = title_facts.kind AND d.id = title_facts.id AND d.sub = '' AND json_valid(d.json)
);

DROP TRIGGER title_facts_kept;
CREATE TRIGGER title_facts_kept AFTER INSERT ON tmdb_docs WHEN new.sub = '' AND new.kind IN ('movie', 'tv') AND json_valid(new.json)
BEGIN
  INSERT OR REPLACE INTO title_facts(kind, id, genres, language, certification, collection, collection_name)
    VALUES (new.kind, new.id, json_extract(new.json, '$.genreIds'), json_extract(new.json, '$.originalLanguage'),
            json_extract(new.json, '$.certification'), json_extract(new.json, '$.collection[0]'), json_extract(new.json, '$.collection[1]'));
END;
