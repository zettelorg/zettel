-- Accounts are global: one row per person on this instance, whatever workspaces they are in.
-- Ids are UUIDv7 made in Rust, so no id column has a default: a forgotten bind fails loudly.

CREATE TABLE instance_settings (
    singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CONSTRAINT instance_settings_singleton CHECK (singleton),
    setup_token_sha256 BYTEA CONSTRAINT instance_settings_setup_token CHECK (octet_length(setup_token_sha256) = 32),
    claimed_at TIMESTAMPTZ,
    CONSTRAINT instance_settings_claimed CHECK (claimed_at IS NULL OR setup_token_sha256 IS NULL)
);
INSERT INTO instance_settings DEFAULT VALUES;

CREATE TABLE users (
    id UUID PRIMARY KEY,
    email TEXT NOT NULL,
    display_name TEXT NOT NULL,
    password_hash TEXT, -- NULL: no password sign-in (single sign-on later)
    instance_role TEXT NOT NULL DEFAULT 'user',
    disabled_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT users_email_key UNIQUE (email),
    CONSTRAINT users_email_check CHECK (email = lower(email) AND char_length(email) BETWEEN 3 AND 254),
    CONSTRAINT users_display_name_check CHECK (display_name = btrim(display_name) AND char_length(display_name) BETWEEN 1 AND 100),
    CONSTRAINT users_instance_role_check CHECK (instance_role IN ('user', 'admin'))
);

-- Seam for single sign-on. Keyed on (issuer, subject), never on email.
CREATE TABLE identities (
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL,
    user_id UUID NOT NULL REFERENCES users ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (issuer, subject)
);
CREATE INDEX identities_user ON identities (user_id);

CREATE TABLE sessions (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users ON DELETE CASCADE,
    token_sha256 BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL, -- absolute limit; the idle limit is computed from last_seen_at
    ip INET,
    user_agent TEXT,
    CONSTRAINT sessions_token_key UNIQUE (token_sha256),
    CONSTRAINT sessions_token_check CHECK (octet_length(token_sha256) = 32),
    CONSTRAINT sessions_user_agent_check CHECK (char_length(user_agent) <= 400)
);
CREATE INDEX sessions_user ON sessions (user_id);

CREATE TABLE password_resets (
    token_sha256 BYTEA PRIMARY KEY CONSTRAINT password_resets_token_check CHECK (octet_length(token_sha256) = 32),
    user_id UUID NOT NULL REFERENCES users ON DELETE CASCADE,
    created_by UUID REFERENCES users ON DELETE SET NULL, -- NULL: made on the command line
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT password_resets_user_key UNIQUE (user_id) -- a new link replaces the old one
);
CREATE INDEX password_resets_created_by ON password_resets (created_by);

CREATE TABLE instance_audit_log (
    id UUID PRIMARY KEY,
    actor_id UUID REFERENCES users ON DELETE SET NULL, -- NULL: the command line, or a deleted account
    action TEXT NOT NULL,
    subject_id UUID,
    detail TEXT CONSTRAINT instance_audit_log_detail_check CHECK (char_length(detail) <= 1000),
    at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX instance_audit_log_actor ON instance_audit_log (actor_id);
