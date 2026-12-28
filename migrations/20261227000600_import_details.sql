-- What an import has to know of each note, so that a server that starts again can go on with it, and somebody
-- who looks at it later finds what is different on which page.

ALTER TABLE imports
    ADD COLUMN outcome JSONB, -- `ImportOutcome`, for 'done'
    ADD COLUMN made INTEGER, -- how many notes had become pages when it ended before all of them had
    -- The start of a server that works on it, and how many have begun with it since it last got on. An archive
    -- that brings down every server that opens it must not do so for ever.
    ADD COLUMN taken_by UUID,
    ADD COLUMN tries SMALLINT NOT NULL DEFAULT 0,
    -- When something was done for it last, counted in turns: see `import_turns`.
    ADD COLUMN turn BIGINT,
    -- How often there was a reason to store the links of its pages since that was done last: it has ended, or a later
    -- one that made pages which its own name.
    ADD COLUMN links_due INTEGER NOT NULL DEFAULT 0,
    -- What `import_items.raw` counts for the workspace. Somebody can delete that part, which goes in steps. The rest
    -- of the items stays for good: which note became which page.
    ADD COLUMN record_bytes BIGINT NOT NULL DEFAULT 0 CHECK (record_bytes >= 0),
    ADD COLUMN raw_goes BOOLEAN NOT NULL DEFAULT FALSE,
    DROP CONSTRAINT imports_finished_check,
    ADD CONSTRAINT imports_finished_check CHECK (status <> 'done' OR (finished_at IS NOT NULL AND outcome IS NOT NULL)),
    ADD CONSTRAINT imports_made_check
        CHECK (status NOT IN ('failed', 'cancelled') OR (made IS NULL) = (root_page_id IS NULL));

-- Imports take turns, and those of a workspace count together: whoever had one longest ago is the next.
CREATE SEQUENCE import_turns;
CREATE INDEX imports_to_do ON imports (workspace_id)
    WHERE status IN ('analysing', 'importing') OR links_due > 0 OR raw_goes;

CREATE FUNCTION import_record_counted() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    more BIGINT := coalesce(CASE WHEN TG_OP <> 'DELETE' THEN NEW.record_bytes END, 0)
                 - coalesce(CASE WHEN TG_OP <> 'INSERT' THEN OLD.record_bytes END, 0);
BEGIN
    IF more > 0 THEN
        INSERT INTO workspace_storage AS s (workspace_id, charged_bytes) VALUES (NEW.workspace_id, more)
        ON CONFLICT (workspace_id) DO UPDATE SET charged_bytes = s.charged_bytes + excluded.charged_bytes;
    ELSIF more < 0 THEN
        -- The workspace may be gone, and this with it.
        UPDATE workspace_storage SET charged_bytes = charged_bytes + more WHERE workspace_id = OLD.workspace_id;
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER import_record_counted AFTER INSERT OR UPDATE OR DELETE ON imports
    FOR EACH ROW EXECUTE FUNCTION import_record_counted();

ALTER TABLE import_items
    ADD COLUMN warnings JSONB NOT NULL DEFAULT '[]', -- a list of `WarningCount`
    -- The analysis has looked at its content. Before that it knows what the list of notes says.
    ADD COLUMN is_read BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN attachments JSONB NOT NULL DEFAULT '[]', -- its own, each as `[id, size]`
    ADD COLUMN shows TEXT[] NOT NULL DEFAULT '{}', -- the attachments that its page shows, whosever they are
    ADD COLUMN copies TEXT[] NOT NULL DEFAULT '{}', -- those of its own with the same bytes as one that its page shows
    -- The analysis has found that its content cannot become a page.
    ADD COLUMN is_hopeless BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN unlinked TEXT[] NOT NULL DEFAULT '{}', -- its attachments that no page would show
    ADD COLUMN file_count INTEGER NOT NULL DEFAULT 0, -- the files that its page needs
    -- What its files count for the workspace, and those attachments: see `storage_charge`.
    ADD COLUMN files_charge BIGINT NOT NULL DEFAULT 0,
    ADD COLUMN unlinked_charge BIGINT NOT NULL DEFAULT 0,
    -- The pages below its own on which it goes on, because it is too much for one.
    ADD COLUMN further_pages UUID[] NOT NULL DEFAULT '{}',
    -- The pages that its pages name and that were not there when they were made: `page_link` needs both.
    ADD COLUMN links_ahead UUID[] NOT NULL DEFAULT '{}';
CREATE INDEX import_items_unread ON import_items (import_id, ordinal) WHERE state = 'pending' AND NOT is_read;
CREATE INDEX import_items_links_ahead ON import_items (import_id, ordinal) WHERE links_ahead <> '{}';

-- Another import finds the page by it, or the id that the page was to have. A note whose page could not have its
-- content is not imported again and again either.
DROP INDEX import_items_source;
CREATE INDEX import_items_source ON import_items (source_id) WHERE state <> 'skipped' AND state <> 'clone';

-- While 'uploading': the import that the bytes are for, as its archive or as files of its pages. With it they
-- go as soon as the import is over. No foreign key, because they may outlive it for a moment.
ALTER TABLE blobs ADD COLUMN import_id UUID;
CREATE INDEX blobs_of_import ON blobs (import_id) WHERE import_id IS NOT NULL AND state = 'uploading';

-- An ordinary collection of a few years has two gigabytes. The upload is a stream, for which the room is taken first.
ALTER TABLE instance_settings
    ALTER COLUMN max_import_bytes SET DEFAULT 8589934592, -- 8 GiB
    DROP CONSTRAINT instance_settings_max_import,
    ADD CONSTRAINT instance_settings_max_import CHECK (max_import_bytes BETWEEN 1048576 AND 68719476736); -- 64 GiB
UPDATE instance_settings SET max_import_bytes = 8589934592 WHERE max_import_bytes = 2147483648;

-- What a change can have made, now that somebody can upload an export.
ALTER TABLE done_changes
    DROP CONSTRAINT done_changes_made_kind_check,
    ADD CONSTRAINT done_changes_made_kind_check CHECK (made_kind IN (
        'page', 'copy', 'space', 'group', 'workspace', 'file', 'files', 'tag', 'import', 'invite', 'token'
    ));
