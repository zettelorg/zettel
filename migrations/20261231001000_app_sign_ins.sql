-- Signing in to the desktop app through the browser of the system.

-- An attempt that a browser makes for the app: what the app gave it. It is no secret, and nothing of it lets
-- anybody in. The browser brings the answer to 127.0.0.1 at this port, with this state.
ALTER TABLE sso_attempts
    ADD COLUMN app_purpose TEXT CONSTRAINT sso_attempts_app_purpose_check
        CHECK (app_purpose IN ('sign_in', 'again', 'link')),
    -- SHA-256 of what only the app has.
    ADD COLUMN app_challenge BYTEA CONSTRAINT sso_attempts_app_challenge_check CHECK (octet_length(app_challenge) = 32),
    ADD COLUMN app_state BYTEA CONSTRAINT sso_attempts_app_state_check CHECK (octet_length(app_state) = 32),
    ADD COLUMN app_port INTEGER CONSTRAINT sso_attempts_app_port_check CHECK (app_port BETWEEN 1024 AND 65535),
    DROP CONSTRAINT sso_attempts_purpose_check,
    ADD CONSTRAINT sso_attempts_purpose_check
        CHECK (purpose IN ('sign_in', 'again', 'invite', 'link', 'password_link', 'app')),
    ADD CONSTRAINT sso_attempts_app_shape CHECK (
        num_nonnulls(app_purpose, app_challenge, app_state, app_port) = CASE purpose WHEN 'app' THEN 4 ELSE 0 END);

-- The provider has said who it is, and the app has nothing yet. First the browser is asked, and holds the
-- secret of the question. A yes takes that away and makes a code, which the app exchanges for its session.
-- There is no session before that, and no account that a yes would make.
CREATE TABLE sso_app_sign_ins (
    id UUID PRIMARY KEY,
    -- Exactly one of the two: the question is open, or somebody said yes to it. A no deletes the row.
    secret_sha256 BYTEA CONSTRAINT sso_app_sign_ins_secret_key UNIQUE
        CONSTRAINT sso_app_sign_ins_secret_check CHECK (octet_length(secret_sha256) = 32),
    code_sha256 BYTEA CONSTRAINT sso_app_sign_ins_code_key UNIQUE
        CONSTRAINT sso_app_sign_ins_code_check CHECK (octet_length(code_sha256) = 32),
    -- As in the attempt.
    purpose TEXT NOT NULL CONSTRAINT sso_app_sign_ins_purpose_check CHECK (purpose IN ('sign_in', 'again', 'link')),
    challenge BYTEA NOT NULL CONSTRAINT sso_app_sign_ins_challenge_check CHECK (octet_length(challenge) = 32),
    state BYTEA NOT NULL CONSTRAINT sso_app_sign_ins_state_check CHECK (octet_length(state) = 32),
    port INTEGER NOT NULL CONSTRAINT sso_app_sign_ins_port_check CHECK (port BETWEEN 1024 AND 65535),
    -- What the provider said, for when the app comes.
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL,
    sid TEXT,
    email TEXT,
    display_name TEXT,
    name TEXT,
    groups TEXT[] NOT NULL, -- empty also if it said nothing about groups that can be read
    auth_time TIMESTAMPTZ, -- as in `sso_sessions`
    -- Whom the question names.
    who TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT sso_app_sign_ins_shape CHECK (
        num_nonnulls(secret_sha256, code_sha256) = 1
        AND (auth_time IS NOT NULL) = (purpose IN ('again', 'link')))
);
CREATE INDEX sso_app_sign_ins_subject ON sso_app_sign_ins (issuer, subject);
CREATE INDEX sso_app_sign_ins_sid ON sso_app_sign_ins (sid) WHERE sid IS NOT NULL;
CREATE INDEX sso_app_sign_ins_expires ON sso_app_sign_ins (expires_at);
