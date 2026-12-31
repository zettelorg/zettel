-- A note in a folder of Markdown has no id. Its `source_id` is its path, which begins with a `/`. Two folders can have the same
-- paths, so an import keeps a number for the text of each such note: two imports are of one folder if most of what both have
-- says the same.
ALTER TABLE import_items
    ADD COLUMN source_sum BIGINT; -- another number for another text; NULL for a note with an id
