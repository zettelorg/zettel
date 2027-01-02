-- The report of an import says that a link was removed, and nobody could find out which one. Each note keeps the first few
-- texts that its warnings are about. They are pieces of private notes, for whoever has made the import alone, and go with the
-- rest of its record.
ALTER TABLE import_items
    -- A list of `[warning, [{"text", "count"}]]`.
    ADD COLUMN details JSONB NOT NULL DEFAULT '[]'
        CONSTRAINT import_items_details_check CHECK (jsonb_typeof(details) = 'array');
ALTER TABLE imports
    -- How many bytes of these there were while it was analysed. More than a limit are not kept.
    ADD COLUMN details_bytes BIGINT NOT NULL DEFAULT 0
        CONSTRAINT imports_details_bytes_check CHECK (details_bytes >= 0);
