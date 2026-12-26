-- Uploaded files. A `files` row belongs to one page; several rows may share one blob, inside one
-- workspace only. A blob's bytes are where its store says. An 'archive' is the ZIP of an import: it
-- belongs to that import alone, is never shared with a page, and is deleted with the import's end.

CREATE TABLE blob_stores (
    id SMALLINT PRIMARY KEY,
    kind TEXT NOT NULL CONSTRAINT blob_stores_kind_check CHECK (kind IN ('postgres')),
    is_default BOOLEAN NOT NULL
);
CREATE UNIQUE INDEX blob_stores_default ON blob_stores (is_default) WHERE is_default;
INSERT INTO blob_stores (id, kind, is_default) VALUES (1, 'postgres', TRUE);

ALTER TABLE instance_settings
    ADD COLUMN max_file_bytes BIGINT NOT NULL DEFAULT 268435456 -- 256 MiB
        CONSTRAINT instance_settings_max_file CHECK (max_file_bytes BETWEEN 1048576 AND 4294967295),
    ADD COLUMN max_import_bytes BIGINT NOT NULL DEFAULT 2147483648 -- 2 GiB
        CONSTRAINT instance_settings_max_import CHECK (max_import_bytes BETWEEN 1048576 AND 4294967295),
    ADD COLUMN workspace_quota_bytes BIGINT NOT NULL DEFAULT 21474836480 -- 20 GiB
        CONSTRAINT instance_settings_quota CHECK (workspace_quota_bytes >= 0);

CREATE TABLE blobs (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id UUID NOT NULL,
    store_id SMALLINT NOT NULL REFERENCES blob_stores,
    state TEXT NOT NULL CONSTRAINT blobs_state_check CHECK (state IN ('uploading', 'ready', 'archive')),
    -- While uploading: the size the client announced, so that it counts toward the quota at once.
    size_bytes BIGINT NOT NULL CONSTRAINT blobs_size_check CHECK (size_bytes >= 0),
    sha256 BYTEA CONSTRAINT blobs_sha256_check CHECK (octet_length(sha256) = 32),
    media_type TEXT, -- found in the bytes, never taken from the client
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    unused_since TIMESTAMPTZ, -- since when no page has it
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT blobs_ready_check CHECK (state = 'uploading' OR (sha256 IS NOT NULL AND media_type IS NOT NULL))
);
CREATE UNIQUE INDEX blobs_content_key ON blobs (sha256, workspace_id) WHERE state = 'ready';
CREATE INDEX blobs_uploading ON blobs (created_at) WHERE state = 'uploading';

CREATE TABLE blob_chunks (
    workspace_id UUID NOT NULL,
    blob_id UUID NOT NULL,
    seq INTEGER NOT NULL CONSTRAINT blob_chunks_seq_check CHECK (seq >= 0),
    data BYTEA NOT NULL CONSTRAINT blob_chunks_data_check CHECK (octet_length(data) BETWEEN 1 AND 262144),
    PRIMARY KEY (workspace_id, blob_id, seq),
    CONSTRAINT blob_chunks_blob_fkey FOREIGN KEY (workspace_id, blob_id) REFERENCES blobs ON DELETE CASCADE
);
ALTER TABLE blob_chunks ALTER COLUMN data SET STORAGE EXTERNAL;

CREATE TABLE files (
    workspace_id UUID NOT NULL,
    id UUID NOT NULL,
    page_id UUID NOT NULL,
    blob_id UUID NOT NULL,
    name TEXT NOT NULL CONSTRAINT files_name_check CHECK (char_length(name) BETWEEN 1 AND 255),
    created_by UUID REFERENCES users ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT files_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE,
    CONSTRAINT files_blob_fkey FOREIGN KEY (workspace_id, blob_id) REFERENCES blobs
);
CREATE INDEX files_page ON files (page_id);
CREATE INDEX files_blob ON files (blob_id);
CREATE INDEX files_created_by ON files (created_by);
