-- How much room files take in a workspace, and what becomes of their bytes when they are gone.

-- What a file counts, whatever its size is exactly: whoever sees how full a workspace is must not learn the
-- size of a file that they cannot open. Up to 1 MiB it is rounded up to 64 KiB, so that many small pictures do
-- not fill a workspace, and above that to whole MiB. The only place that says so.
CREATE FUNCTION storage_charge(size BIGINT) RETURNS BIGINT LANGUAGE sql IMMUTABLE PARALLEL SAFE
RETURN CASE WHEN size <= 1048576 THEN greatest(1, (size + 65535) / 65536) * 65536
            ELSE (size + 1048575) / 1048576 * 1048576 END;

-- The sum of what everybody counts for these bytes who has sent them. They are stored once, and count each
-- time: otherwise whoever sends a file would find out that somebody has it, by the room that is left.
ALTER TABLE blobs ADD COLUMN charged_bytes BIGINT;
UPDATE blobs SET charged_bytes = storage_charge(size_bytes);
ALTER TABLE blobs ALTER COLUMN charged_bytes SET NOT NULL,
    ADD CONSTRAINT blobs_charged_check CHECK (charged_bytes >= storage_charge(size_bytes));

-- The sum of the above, so that nobody has to add it up while others wait to write. The triggers below keep
-- it. A workspace without a row has no files.
CREATE TABLE workspace_storage (
    workspace_id UUID PRIMARY KEY REFERENCES workspaces ON DELETE CASCADE,
    charged_bytes BIGINT NOT NULL CONSTRAINT workspace_storage_charged_check CHECK (charged_bytes >= 0)
);
INSERT INTO workspace_storage SELECT workspace_id, sum(charged_bytes) FROM blobs GROUP BY workspace_id;

-- Blobs that are gone, and whose bytes are not deleted yet. A large workspace has so many that deleting them
-- with it would take minutes and block everything meanwhile. So they do not go with their blob; this says
-- which are left, and the server deletes them a few at a time. It outlives the workspace, and so does not
-- refer to it.
CREATE TABLE dropped_blobs (
    workspace_id UUID NOT NULL,
    blob_id UUID NOT NULL,
    store_id SMALLINT NOT NULL REFERENCES blob_stores,
    PRIMARY KEY (workspace_id, blob_id)
);
ALTER TABLE blob_chunks DROP CONSTRAINT blob_chunks_blob_fkey;

CREATE FUNCTION blobs_added() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO workspace_storage AS s (workspace_id, charged_bytes)
    SELECT workspace_id, sum(charged_bytes) FROM added GROUP BY workspace_id
    ON CONFLICT (workspace_id) DO UPDATE SET charged_bytes = s.charged_bytes + excluded.charged_bytes;
    RETURN NULL;
END $$;
CREATE TRIGGER blobs_added AFTER INSERT ON blobs
    REFERENCING NEW TABLE AS added FOR EACH STATEMENT EXECUTE FUNCTION blobs_added();

CREATE FUNCTION blobs_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE workspace_storage s SET charged_bytes = s.charged_bytes + changed.by
      FROM (SELECT workspace_id, sum(n.charged_bytes - o.charged_bytes) AS by
              FROM old_rows o JOIN new_rows n USING (workspace_id, id) GROUP BY workspace_id) changed
     WHERE s.workspace_id = changed.workspace_id AND changed.by <> 0;
    RETURN NULL;
END $$;
CREATE TRIGGER blobs_changed AFTER UPDATE ON blobs
    REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows
    FOR EACH STATEMENT EXECUTE FUNCTION blobs_changed();

-- Also when they go with their workspace.
CREATE FUNCTION blobs_dropped() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO dropped_blobs (workspace_id, blob_id, store_id)
    SELECT workspace_id, id, store_id FROM dropped;
    UPDATE workspace_storage s SET charged_bytes = s.charged_bytes - gone.charged_bytes
      FROM (SELECT workspace_id, sum(charged_bytes) AS charged_bytes FROM dropped GROUP BY workspace_id) gone
     WHERE s.workspace_id = gone.workspace_id;
    RETURN NULL;
END $$;
CREATE TRIGGER blobs_dropped AFTER DELETE ON blobs
    REFERENCING OLD TABLE AS dropped FOR EACH STATEMENT EXECUTE FUNCTION blobs_dropped();

-- The files of a page come in parts, in the order of their ids.
DROP INDEX files_page;
CREATE INDEX files_page ON files (page_id, id);
