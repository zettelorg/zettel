-- What a person sees of the versions of a page, and which of them are kept as they get older.
ALTER TABLE page_revision
    -- Somebody has called it something. It is never deleted by itself then.
    ADD COLUMN name TEXT CONSTRAINT page_revision_name_check CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 100),
    -- The letters of the text, so that a list can say how much a version has more than the one before it without
    -- reading either. NULL: it is from before they were counted.
    ADD COLUMN letters INTEGER CONSTRAINT page_revision_letters_check CHECK (letters >= 0),
    -- The last step of thinning that has looked at it and left it: see `crates/db/src/body/thinning.rs`. 0: none has.
    ADD COLUMN thinned SMALLINT NOT NULL DEFAULT 0 CONSTRAINT page_revision_thinned_check CHECK (thinned BETWEEN 0 AND 4);

-- Versions are in the order of what they are of. Their ids are not, if the clock of the server was set back.
DROP INDEX page_revision_page;
CREATE INDEX page_revision_page ON page_revision (page_id, generation, seq);

-- Each step finds what has become old enough for it, and never reads the rest.
CREATE INDEX page_revision_thinned ON page_revision (thinned, created_at) WHERE thinned < 4;
