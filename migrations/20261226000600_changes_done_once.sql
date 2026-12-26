-- Changes that whoever asked for them gave a key, so that a request that arrives twice changes something
-- once. A row is written in the transaction of its change, before anything else there: it exists exactly if
-- the change does. They go after a day.
--
-- Neither the key nor the request is stored. A request can have a password in it, and is hashed together with
-- the key: whoever reads this table has no key, and so nothing to try passwords on.
CREATE TABLE done_changes (
    user_id UUID NOT NULL, -- the account, or the owner of the API token
    key_sha256 BYTEA NOT NULL,
    request_sha256 BYTEA NOT NULL, -- the same key for something else is a mistake
    at TIMESTAMPTZ NOT NULL DEFAULT now(),
    made_kind TEXT, -- what is new, if something is
    made_id UUID,   -- no foreign keys: a key outlives what it made
    made_in UUID,   -- the workspace
    PRIMARY KEY (user_id, key_sha256),
    CONSTRAINT done_changes_user_id_fkey FOREIGN KEY (user_id) REFERENCES users ON DELETE CASCADE,
    CONSTRAINT done_changes_key_check CHECK (octet_length(key_sha256) = 32),
    CONSTRAINT done_changes_request_check CHECK (octet_length(request_sha256) = 32),
    CONSTRAINT done_changes_made_check CHECK (num_nulls(made_kind, made_id, made_in) IN (0, 3)),
    CONSTRAINT done_changes_made_kind_check
        CHECK (made_kind IN ('page', 'space', 'group', 'workspace', 'invite', 'token'))
);
-- For how many an account has.
CREATE INDEX done_changes_user_at ON done_changes (user_id, at);
