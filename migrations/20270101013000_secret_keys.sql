-- With which secret keys of the server (ZETTEL_SECRET_KEY) something in this database is sealed or was. Another key takes
-- the place of the one before, and the server then seals everything again: `crates/server/src/sealing.rs`.
CREATE TABLE secret_keys (
    -- Made from the key. Whoever has it can tell whether a key is this one, and cannot make the key of it.
    id BYTEA PRIMARY KEY CONSTRAINT secret_keys_id_check CHECK (octet_length(id) = 32),
    first_used_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    is_present BOOLEAN NOT NULL,
    -- For a key from before: since when nothing is left that is sealed with it. NULL: there may be something.
    nothing_left_at TIMESTAMPTZ,
    CONSTRAINT secret_keys_left_check CHECK (NOT is_present OR nothing_left_at IS NULL)
);

-- What is new is sealed with one key.
CREATE UNIQUE INDEX secret_keys_present_key ON secret_keys (is_present) WHERE is_present;
