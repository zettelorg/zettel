-- Asking the sign-in provider about somebody again, without them.

-- With what the server asks: the refresh token that came with the last sign-in, or with the last answer. One for each
-- connection. `crates/db/src/sso/asking` says how all of this is used.
CREATE TABLE sso_refresh_tokens (
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL,
    id UUID NOT NULL, -- another one with each token: an answer about an older one comes too late
    sealed BYTEA NOT NULL, -- with ZETTEL_SECRET_KEY
    signed_in_at TIMESTAMPTZ NOT NULL DEFAULT now(), -- when the first of these tokens came, each made of the one before
    given_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- When the provider last took a token of theirs since they signed in, and how old the oldest was that it took.
    accepted_at TIMESTAMPTZ,
    accepted_age INTERVAL,
    asked_at TIMESTAMPTZ, -- since when a server is asking. Still there after a while: it never heard an answer
    -- The provider got it, and nobody knows what it answered. It may be good for nothing now.
    maybe_used BOOLEAN NOT NULL DEFAULT FALSE,
    refused_at TIMESTAMPTZ, -- when the provider first refused it, and when it did last
    last_refused_at TIMESTAMPTZ,
    next_at TIMESTAMPTZ, -- when to ask next, if not as usual
    -- This table, as Postgres knows it (its oid), when the token was stored. Another one means that a backup was
    -- restored since, and the provider may have taken the token after that backup.
    kept_in BIGINT NOT NULL,
    PRIMARY KEY (issuer, subject),
    CONSTRAINT sso_refresh_tokens_accepted_check CHECK ((accepted_at IS NULL) = (accepted_age IS NULL)),
    CONSTRAINT sso_refresh_tokens_refused_check CHECK ((refused_at IS NULL) = (last_refused_at IS NULL)),
    CONSTRAINT sso_refresh_tokens_identity_fkey FOREIGN KEY (issuer, subject)
        REFERENCES identities ON UPDATE CASCADE ON DELETE CASCADE
);

-- The token of somebody who has not yet said whether to connect.
ALTER TABLE sso_pending_links ADD COLUMN refresh_sealed BYTEA;

-- Whether the account is disabled because the provider let the person go: suspended. Nothing of it ends for good then,
-- and it is back when the provider knows the person again. FALSE for one that an admin disabled, as all are that exist when this runs.
ALTER TABLE users
    ADD COLUMN disabled_by_provider BOOLEAN NOT NULL DEFAULT FALSE,
    ADD CONSTRAINT users_disabled_by_provider_check CHECK (NOT disabled_by_provider OR disabled_at IS NOT NULL);
