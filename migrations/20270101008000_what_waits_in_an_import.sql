-- What a page of an import has of properties, and names something that is still to come: a page in a relation, or a property of
-- a database that is made later. It is stored with the last links (`links_ahead`), once that is there.
ALTER TABLE import_items
    ADD COLUMN values_ahead JSONB NOT NULL DEFAULT '[]'
        CONSTRAINT import_items_values_ahead_check CHECK (jsonb_typeof(values_ahead) = 'array'),
    -- How much there is to store of it, counted as links are, so that one step does not take on too much.
    ADD COLUMN ahead_weight INTEGER NOT NULL DEFAULT 0
        CONSTRAINT import_items_ahead_weight_check CHECK (ahead_weight >= 0),
    -- The properties of the workspace that the page names, as the analysis has found them. Before it starts, whoever imports it
    -- is told which of them the workspace has already as something else.
    ADD COLUMN needs JSONB NOT NULL DEFAULT '[]'
        CONSTRAINT import_items_needs_check CHECK (jsonb_typeof(needs) = 'array');

-- For whoever stores the last of both.
DROP INDEX import_items_links_ahead;
CREATE INDEX import_items_ahead ON import_items (import_id, ordinal) WHERE links_ahead <> '{}' OR values_ahead <> '[]';
-- For a later import of the same page, which says what that still waits for. Few pages wait for anything.
CREATE INDEX import_items_waiting ON import_items (page_id) WHERE values_ahead <> '[]';
