-- Asking the sign-in provider about somebody again, without them.

-- With what the server asks: the refresh token that came with the last sign-in, or with the last answer. One for each
-- connection. `crates/db/src/sso/asking` says how all of this is used.
CREATE TABLE sso_refresh_tokens (
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL,
    id UUID NOT NULL, -- another one with each token: an answer about an older one comes too late
    sealed BYTEA NOT NULL, -- with ZETTEL_SECRET_KEY
    signed_in_at TIMESTAMPTZ NOT NULL DEFAULT now(), -- when the first of these tokens came, each made of the one before
    -- The earliest that the provider may count all that came of that sign-in from: when they logged in there, which may
    -- be long before.
    began_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    given_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- When the last question began to which the provider has said that it knows them since they signed in, and how old the
    -- oldest token was that it took.
    accepted_at TIMESTAMPTZ,
    accepted_age INTERVAL,
    asked_at TIMESTAMPTZ, -- since when a server is asking. Still there after a while: it never heard an answer
    question UUID, -- another one each time that a server begins to ask
    -- Since when it may be good for nothing for a reason of its own, such as that the provider got it and nobody knows what
    -- it answered. Over when the provider takes it at a question that began later.
    doubted_at TIMESTAMPTZ,
    refused_at TIMESTAMPTZ, -- when the provider first refused it, and when it did last
    last_refused_at TIMESTAMPTZ,
    -- When the provider last said that a session of theirs is over, if it had taken this token shortly before.
    logged_out_at TIMESTAMPTZ,
    next_at TIMESTAMPTZ, -- when to ask next, if not as usual
    called_at TIMESTAMPTZ, -- when somebody last wanted that sooner. An older answer does not change it
    PRIMARY KEY (issuer, subject),
    CONSTRAINT sso_refresh_tokens_accepted_check CHECK ((accepted_at IS NULL) = (accepted_age IS NULL)),
    CONSTRAINT sso_refresh_tokens_refused_check CHECK ((refused_at IS NULL) = (last_refused_at IS NULL)),
    CONSTRAINT sso_refresh_tokens_identity_fkey FOREIGN KEY (issuer, subject)
        REFERENCES identities ON UPDATE CASCADE ON DELETE CASCADE
);

-- That a server has looked after those tokens without a gap: it says so every half minute. After a gap this may be
-- an older state of the database, and the provider may have taken a token since.
CREATE TABLE sso_watch (
    singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CONSTRAINT sso_watch_singleton CHECK (singleton),
    seen_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- The table of the tokens, as Postgres knows it (its oid), and which Postgres that is (its system identifier; NULL if it
    -- does not say). Another one of either: this database was made from a dump.
    table_oid BIGINT NOT NULL,
    cluster TEXT,
    timeline TEXT -- of Postgres: another one after a failover, or after it was put back to a point in time
);

-- The token of somebody who has not yet said whether to connect.
ALTER TABLE sso_pending_links ADD COLUMN refresh_sealed BYTEA;

-- Whether the account is disabled because the provider let the person go: suspended. Nothing of it ends for good then,
-- and it is back when the provider knows the person again. FALSE for one that an admin disabled, as all are that exist when this runs.
ALTER TABLE users
    ADD COLUMN disabled_by_provider BOOLEAN NOT NULL DEFAULT FALSE,
    ADD CONSTRAINT users_disabled_by_provider_check CHECK (NOT disabled_by_provider OR disabled_at IS NOT NULL);
