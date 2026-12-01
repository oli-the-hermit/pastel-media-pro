-- Who is in the library's titles, and who made them, out of TMDB's answers (tmdb_docs): to open someone's page and to
-- find titles by a name (Plan 4). Filled as answers are kept, and once from those kept before (people.rs).
CREATE TABLE people (
  id INTEGER PRIMARY KEY,                               -- TMDB's number
  name TEXT NOT NULL,
  folded TEXT NOT NULL                                  -- lower case, no accents: what a search compares
);
CREATE TABLE credits (
  kind TEXT NOT NULL,                                   -- movie or tv
  title INTEGER NOT NULL,                               -- TMDB's number of the title
  person INTEGER NOT NULL,
  part TEXT NOT NULL,                                   -- cast or a job ("Director")
  PRIMARY KEY (kind, title, person, part)
);
CREATE INDEX credits_person ON credits(person);
CREATE INDEX lookups_external ON lookups(external_id);
