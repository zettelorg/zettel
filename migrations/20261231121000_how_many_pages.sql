-- How many pages a change by a program was about, if there was more than one: the line has room to name one, and none then.
ALTER TABLE token_activity
    ADD COLUMN page_count INTEGER,
    ADD CONSTRAINT token_activity_page_count_check CHECK (
        page_count IS NULL OR (page_count > 1 AND subject_id IS NULL)
    );
