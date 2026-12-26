-- A change that a program tried and that its token, or the role of its owner, did not allow. The owner wants
-- to see exactly those, and a program that tries in a loop must not fill the table: all refusals of one token,
-- way in, operation and reason within one hour are one line, which counts them.
ALTER TABLE token_activity
    ADD COLUMN attempts INTEGER NOT NULL DEFAULT 1,
    -- The hour of a line that counts refusals; NULL for a line about one change that was begun.
    ADD COLUMN refused_in TIMESTAMPTZ,
    ADD CONSTRAINT token_activity_attempts_check CHECK (attempts >= 1),
    ADD CONSTRAINT token_activity_refused_check CHECK (refused_in IS NULL OR outcome IS NOT NULL);
CREATE UNIQUE INDEX token_activity_refused
    ON token_activity (workspace_id, token_id, via, operation, outcome, refused_in)
    WHERE refused_in IS NOT NULL;
