-- A server has started without this key from before, and with no other in its settings: whoever runs it knows, or was told. NULL
-- for one that was never missing, or is there again. A start that names other keys and not this one is refused while this is
-- NULL and something opens with no key.
ALTER TABLE secret_keys
    ADD COLUMN missing_since TIMESTAMPTZ,
    ADD CONSTRAINT secret_keys_missing_check CHECK (missing_since IS NULL OR NOT is_present AND nothing_left_at IS NULL);

-- Since when no key of the server opens the token. It is kept, because the key may come back, and nobody is asked about with it.
ALTER TABLE sso_refresh_tokens ADD COLUMN closed_at TIMESTAMPTZ;
