-- What a page means, for search: the numbers that a model on this server has made of its pieces (`crates/meaning`). It
-- can be made again of the page at any time, but that takes hours for a large workspace, so it is stored and backups have it.
-- No text is in here, and yet the numbers say much of what is: they need the same protection.
CREATE TABLE page_meaning (
    workspace_id UUID NOT NULL,
    page_id UUID NOT NULL,
    -- `pages.search_version` as it was when the page was read. Another one means that it is read again.
    search_version UUID NOT NULL,
    -- By which model, and how the page was cut. What another one has made is of no use.
    made_by BYTEA NOT NULL,
    of_text BYTEA NOT NULL,
    -- By itself, because some readers are not told what people say.
    of_comments BYTEA NOT NULL,
    PRIMARY KEY (workspace_id, page_id),
    CONSTRAINT page_meaning_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE,
    CONSTRAINT page_meaning_made_by_check CHECK (octet_length(made_by) = 16)
);
-- Such numbers do not get smaller by packing them.
ALTER TABLE page_meaning ALTER COLUMN of_text SET STORAGE EXTERNAL, ALTER COLUMN of_comments SET STORAGE EXTERNAL;
