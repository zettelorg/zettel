-- The example resource behind GET/POST /api/items.
--
-- `id` is a UUID so it can cross the JSON boundary as a string (a BIGINT would not fit in a
-- JavaScript number). `gen_random_uuid()` is built into Postgres 13+.
--
-- `position` gives a stable insertion order for listing; UUIDv4 has none. It never leaves the
-- database.
--
-- The CHECK mirrors `app_api::ItemName` (already trimmed, 1..=200 characters), so a row that
-- bypassed the API still cannot hold a name the API would reject.
CREATE TABLE items (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    position BIGINT GENERATED ALWAYS AS IDENTITY UNIQUE,
    name TEXT NOT NULL CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 200)
);
