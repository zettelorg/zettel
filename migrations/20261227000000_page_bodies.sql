-- Page bodies. A body is a Yjs document: one snapshot, and a log of the updates after it.
--
-- A page without a row in `page_doc` has never been edited and is empty. The row is made when the
-- page is first opened for editing, or together with the page when it starts with content.

-- Which server may write bodies. Every flush and every compaction reads this row FOR SHARE and
-- compares the epoch, so a server that lost its place cannot commit. No row: nobody has started yet.
CREATE TABLE server_writer (
    singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CONSTRAINT server_writer_singleton CHECK (singleton),
    epoch UUID NOT NULL,
    started_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE page_doc (
    workspace_id UUID NOT NULL,
    page_id UUID NOT NULL,
    -- Goes up when the page starts over with a new document: after damage, or when too many browsers
    -- have written in the old one.
    generation INTEGER NOT NULL DEFAULT 1 CONSTRAINT page_doc_generation_check CHECK (generation >= 1),
    snapshot BYTEA NOT NULL DEFAULT '\x0000', -- the empty document in the Yjs V1 encoding
    snapshot_sha256 BYTEA NOT NULL GENERATED ALWAYS AS (sha256(snapshot)) STORED,
    -- The snapshot holds the updates 1 to snapshot_seq, all of them and no other.
    snapshot_seq BIGINT NOT NULL DEFAULT 0 CONSTRAINT page_doc_seq_check CHECK (snapshot_seq BETWEEN 0 AND 4294967295),
    -- The epoch that wrote update snapshot_seq. For 0 a random value, which names this log.
    snapshot_writer UUID NOT NULL DEFAULT gen_random_uuid(),
    encoding SMALLINT NOT NULL DEFAULT 1 CONSTRAINT page_doc_encoding_check CHECK (encoding = 1), -- 1: Yjs V1, not compressed
    schema_version INTEGER NOT NULL CONSTRAINT page_doc_schema_check CHECK (schema_version >= 1),
    -- Set: the stored body could not be read. It is not opened for editing until it is recovered.
    damage TEXT CONSTRAINT page_doc_damage_check CHECK (damage IN ('checksum', 'gap', 'snapshot', 'log', 'schema')),
    PRIMARY KEY (workspace_id, page_id),
    CONSTRAINT page_doc_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE
) WITH (toast.autovacuum_vacuum_scale_factor = 0.02, toast.autovacuum_vacuum_threshold = 5000);
ALTER TABLE page_doc ALTER COLUMN snapshot SET STORAGE EXTERNAL;

-- Rows up to snapshot_seq stay for 7 days, for clients that come back. `author_id` has no foreign
-- key: accounts are never deleted, and this is the busiest table.
CREATE TABLE page_doc_update (
    workspace_id UUID NOT NULL,
    page_id UUID NOT NULL,
    generation INTEGER NOT NULL,
    seq BIGINT NOT NULL CONSTRAINT page_doc_update_seq_check CHECK (seq BETWEEN 1 AND 4294967295),
    data BYTEA NOT NULL, -- exactly the bytes a client sent
    author_id UUID, -- who sent it; NULL: the server itself
    writer UUID NOT NULL, -- the epoch of the server that wrote it
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, page_id, generation, seq),
    CONSTRAINT page_doc_update_doc_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES page_doc ON DELETE CASCADE
) WITH (autovacuum_vacuum_scale_factor = 0.05, autovacuum_vacuum_threshold = 2000);
CREATE INDEX page_doc_update_age ON page_doc_update (created_at);

-- Text that an update deleted without its author having seen it, while the browser of whoever wrote it
-- still has the page open and is about to put it back. The row goes with the update that does so, or
-- after 10 seconds, when the server puts the text back itself. It exists so that a crash in these
-- seconds loses nothing. It can get shorter: whoever wrote the text may delete a part of it after all.
-- No route reads it.
--
-- The words come from a document as they are, in UTF-8. They are BYTEA because a document may hold a NUL
-- character and TEXT may not, and a note that cannot be stored would stop the page from being saved.
CREATE TABLE page_doc_unseen (
    workspace_id UUID NOT NULL,
    page_id UUID NOT NULL,
    generation INTEGER NOT NULL,
    -- Up to 2^53 - 1: text that the server had put back can be deleted unseen as well, and the server's own
    -- ids are longer than those of browsers.
    client_id BIGINT NOT NULL CONSTRAINT page_doc_unseen_id_check CHECK (client_id BETWEEN 0 AND 9007199254740991),
    clock BIGINT NOT NULL, -- of the first character when the text was found. It never changes
    -- The clocks of the characters, as pieces in the order in which they read: from starts[n] up to, and
    -- without, ends[n]. That order is not the one of the clocks, so this is no multirange.
    starts BIGINT[] NOT NULL,
    ends BIGINT[] NOT NULL,
    text BYTEA NOT NULL,
    element BYTEA, -- the element it was directly in, such as `codeBlock`
    -- Where it was. No block: it had gone from the document already, and nobody knows. A block and none
    -- before it: it was the first on the page.
    block_id BYTEA,
    after_block_id BYTEA,
    found_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, page_id, generation, client_id, clock),
    CONSTRAINT page_doc_unseen_clocks_check CHECK (
        cardinality(starts) > 0 AND cardinality(starts) = cardinality(ends)
        AND array_position(starts, NULL) IS NULL AND array_position(ends, NULL) IS NULL
    ),
    CONSTRAINT page_doc_unseen_doc_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES page_doc ON DELETE CASCADE
);

-- A body that could not be read or not be compacted, kept when the page starts over from its text.
CREATE TABLE page_doc_damaged (
    workspace_id UUID NOT NULL,
    page_id UUID NOT NULL,
    generation INTEGER NOT NULL, -- its log rows are kept too, whatever their age
    snapshot BYTEA NOT NULL,
    snapshot_seq BIGINT NOT NULL,
    damage TEXT NOT NULL,
    replaced_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, page_id, generation),
    CONSTRAINT page_doc_damaged_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE
);

-- Whose each Yjs client id is. A browser writes only under the id it joined with, and an id belongs to
-- one account for as long as the generation lasts: otherwise one person could write "Ana's next words"
-- and Ana's own would count as known already. Written together with the first update under the id.
CREATE TABLE page_doc_client (
    workspace_id UUID NOT NULL,
    page_id UUID NOT NULL,
    generation INTEGER NOT NULL,
    client_id BIGINT NOT NULL CONSTRAINT page_doc_client_id_check CHECK (client_id BETWEEN 0 AND 4294967295),
    user_id UUID NOT NULL, -- no foreign key, like `page_doc_update.author_id`
    PRIMARY KEY (workspace_id, page_id, generation, client_id),
    CONSTRAINT page_doc_client_doc_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES page_doc ON DELETE CASCADE
);

CREATE TABLE page_revision (
    workspace_id UUID NOT NULL,
    id UUID NOT NULL,
    page_id UUID NOT NULL,
    generation INTEGER NOT NULL,
    seq BIGINT NOT NULL,
    writer UUID NOT NULL, -- with generation and seq: which stored state this is, see `BodyPoint`
    schema_version INTEGER NOT NULL,
    cause TEXT NOT NULL CONSTRAINT page_revision_cause_check CHECK (cause IN ('auto', 'before_restore', 'before_replace', 'before_restart')),
    title TEXT NOT NULL,
    blocks JSONB NOT NULL,
    contributors UUID[] NOT NULL, -- accounts whose edits came since the revision before
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT page_revision_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE
);
CREATE INDEX page_revision_page ON page_revision (page_id, id DESC);

-- What search, backlinks and plain reads use. Rebuilt after edits settle.
CREATE TABLE page_projection (
    workspace_id UUID NOT NULL,
    page_id UUID NOT NULL,
    generation INTEGER NOT NULL,
    seq BIGINT NOT NULL,
    writer UUID NOT NULL,
    projector_version SMALLINT NOT NULL,
    blocks JSONB NOT NULL,
    search_text TEXT NOT NULL, -- `zettel_doc::blocks::SearchText`: one line per block, headings marked
    projected_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, page_id),
    CONSTRAINT page_projection_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE
);

CREATE TABLE page_link (
    workspace_id UUID NOT NULL,
    source_page_id UUID NOT NULL,
    target_page_id UUID NOT NULL,
    PRIMARY KEY (workspace_id, source_page_id, target_page_id),
    CONSTRAINT page_link_source_fkey FOREIGN KEY (workspace_id, source_page_id) REFERENCES pages ON DELETE CASCADE,
    CONSTRAINT page_link_target_fkey FOREIGN KEY (workspace_id, target_page_id) REFERENCES pages ON DELETE CASCADE
);
CREATE INDEX page_link_target ON page_link (target_page_id);
