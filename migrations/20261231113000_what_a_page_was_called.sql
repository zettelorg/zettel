-- What a page was called and its icon, before a program changed it, for the person whose token it was: with it they can
-- put it back. Only what the change made another one: NULL is what it left as it was. An icon of '' is none.
ALTER TABLE token_activity
    ADD COLUMN was_title TEXT,
    ADD COLUMN was_icon TEXT,
    ADD COLUMN was_other_names TEXT[],
    ADD CONSTRAINT token_activity_was_called_check CHECK (
        char_length(was_title) <= 500 AND char_length(was_icon) <= 16
        AND cardinality(was_other_names) <= 10 AND array_position(was_other_names, NULL) IS NULL
        AND char_length(array_to_string(was_other_names, '')) <= 2000
    );
