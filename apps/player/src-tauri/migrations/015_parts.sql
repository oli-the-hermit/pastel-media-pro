-- A film in several files (CD 1, CD 2): what the person said of a file, over what its name says.
-- part: its place among the parts of one copy, from 1; 0 when the person said it is not a part, whatever its name says.
-- part_set: the copy it is a part of, the same for each of its parts.
ALTER TABLE file_titles ADD COLUMN part INTEGER;
ALTER TABLE file_titles ADD COLUMN part_set TEXT;
