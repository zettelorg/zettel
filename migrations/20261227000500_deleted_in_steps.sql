-- What is deleted and has so many rows that it would take longer than one transaction may. It is gone for
-- everybody at once, and the server removes the rows afterwards, some at a time, also after a restart
-- (`crates/db/src/removal.rs`).

-- The members of a deleted workspace go with the mark. Everything that lets somebody into a workspace asks for a
-- member, so nothing else has to know of it but what has no person: jobs, and whoever is about to join.
ALTER TABLE workspaces ADD COLUMN deleted_at TIMESTAMPTZ;
-- Its address is free at once.
ALTER TABLE workspaces DROP CONSTRAINT workspaces_slug_key;
CREATE UNIQUE INDEX workspaces_slug_key ON workspaces (slug) WHERE deleted_at IS NULL;

-- Pages that were deleted get an access list of their own with nobody on it, and this is its mark. Everything
-- that shows pages asks for a list that its reader is on.
ALTER TABLE access_lists ADD COLUMN deleted_at TIMESTAMPTZ,
    ADD CONSTRAINT access_lists_deleted_check
        CHECK (deleted_at IS NULL OR (page_id IS NOT NULL AND inherits_from IS NULL));
CREATE INDEX access_lists_deleted ON access_lists (deleted_at) WHERE deleted_at IS NOT NULL;
