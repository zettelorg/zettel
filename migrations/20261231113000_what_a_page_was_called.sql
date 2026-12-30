-- What a page was called and its icon, before a program changed it, for the person whose token it was, and what the
-- program made of it: with both they can put it back for as long as nobody else has changed it. Only what the change made
-- another one: NULL is what it left as it was. An icon of '' is none.
ALTER TABLE token_activity
    ADD COLUMN was_title TEXT,
    ADD COLUMN became_title TEXT,
    ADD COLUMN was_icon TEXT,
    ADD COLUMN became_icon TEXT,
    ADD COLUMN was_other_names TEXT[],
    ADD COLUMN became_other_names TEXT[],
    ADD CONSTRAINT token_activity_called_check CHECK (
        (was_title IS NULL) = (became_title IS NULL)
        AND (was_icon IS NULL) = (became_icon IS NULL)
        AND (was_other_names IS NULL) = (became_other_names IS NULL)
        AND char_length(was_title) <= 500 AND char_length(became_title) <= 500
        AND char_length(was_icon) <= 16 AND char_length(became_icon) <= 16
        AND cardinality(was_other_names) <= 10 AND cardinality(became_other_names) <= 10
        AND array_position(was_other_names, NULL) IS NULL AND array_position(became_other_names, NULL) IS NULL
        AND char_length(array_to_string(was_other_names, '')) <= 2000
        AND char_length(array_to_string(became_other_names, '')) <= 2000
    );

-- What a page was called goes with the page, however that goes: by itself, with thousands of others, or with its space.
CREATE INDEX token_activity_called ON token_activity (workspace_id, subject_id)
    WHERE was_title IS NOT NULL OR was_icon IS NOT NULL OR was_other_names IS NOT NULL;
CREATE FUNCTION pages_take_their_names_along() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE token_activity a
       SET was_title = NULL, became_title = NULL, was_icon = NULL, became_icon = NULL,
           was_other_names = NULL, became_other_names = NULL
      FROM gone
     WHERE a.workspace_id = gone.workspace_id AND a.subject_id = gone.id
       AND (a.was_title IS NOT NULL OR a.was_icon IS NOT NULL OR a.was_other_names IS NOT NULL);
    RETURN NULL;
END $$;
CREATE TRIGGER pages_take_their_names_along AFTER DELETE ON pages
    REFERENCING OLD TABLE AS gone FOR EACH STATEMENT EXECUTE FUNCTION pages_take_their_names_along();
