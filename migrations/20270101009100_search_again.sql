-- Pages that search has to read again because of something that is not in their rows, and of which there can be very
-- many: the name of a tag, or its end. Whoever changes that only writes down which pages they are, and the server goes
-- through them later, a row at a time. A comment on words is written down here as well, by the save that makes it be there.
CREATE TABLE search_again (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id UUID NOT NULL DEFAULT uuidv7(),
    -- Some of them may be gone when their turn comes.
    pages UUID[] NOT NULL,
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT search_again_pages_check CHECK (cardinality(pages) BETWEEN 1 AND 1000)
);
