-- When each picture was fetched from TMDB (TMDB's terms: nothing of theirs is kept for longer than six months).
-- `last_used_at` moves on whenever a picture is used again, so it can't say this. A picture fetched before this was
-- kept has none: it is dated once by its file's own time (`lookup::date_pictures`), and counts as old till then.
ALTER TABLE images ADD COLUMN fetched_at INTEGER;
