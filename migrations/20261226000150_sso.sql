-- Single sign-on with OpenID Connect. `identities` (identity.sql) stays keyed on (issuer, subject).

ALTER TABLE identities
    -- What the provider last said, for people to recognise the link by. Never used to find an account.
    ADD COLUMN email TEXT,
    ADD COLUMN last_used_at TIMESTAMPTZ,
    -- The provider's group that makes this person an instance admin, in sessions that began at the
    -- provider only. It is not a role of the account: `users.instance_role` is what people gave by hand.
    ADD COLUMN admin_group TEXT,
    ADD CONSTRAINT identities_issuer_check CHECK (char_length(issuer) BETWEEN 1 AND 500),
    ADD CONSTRAINT identities_subject_check CHECK (char_length(subject) BETWEEN 1 AND 255),
    ADD CONSTRAINT identities_email_check CHECK (char_length(email) <= 254),
    -- One link per account and provider, so "disconnect" is unambiguous.
    ADD CONSTRAINT identities_user_issuer_key UNIQUE (user_id, issuer);
DROP INDEX identities_user; -- the new key starts with the same column

-- Sign-ins on their way to the provider and back. The browser holds the secret; this row holds only
-- the hash of the `state` derived from it. A callback deletes the row, so each works once.
CREATE TABLE sso_attempts (
    state_sha256 BYTEA PRIMARY KEY CONSTRAINT sso_attempts_state_check CHECK (octet_length(state_sha256) = 32),
    issuer TEXT NOT NULL,
    -- 'again': as 'sign_in', but the provider must ask for the password again.
    purpose TEXT NOT NULL CONSTRAINT sso_attempts_purpose_check
        CHECK (purpose IN ('sign_in', 'again', 'invite', 'link', 'password_link')),
    return_to TEXT CONSTRAINT sso_attempts_return_check CHECK (char_length(return_to) <= 500),
    -- 'invite': the invite that was open, as its hash.
    invite_sha256 BYTEA CONSTRAINT sso_attempts_invite_check CHECK (octet_length(invite_sha256) = 32),
    -- 'link', 'password_link': the account to connect.
    user_id UUID REFERENCES users ON DELETE CASCADE,
    -- 'link': the session that asked. Signing out meanwhile ends the attempt.
    session_id UUID REFERENCES sessions ON UPDATE CASCADE ON DELETE CASCADE,
    -- 'password_link': SHA-256 of the password hash that was checked. A reset in between changes it.
    password_sha256 BYTEA CONSTRAINT sso_attempts_password_check CHECK (octet_length(password_sha256) = 32),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT sso_attempts_shape CHECK (
        (return_to IS NOT NULL) = (purpose IN ('sign_in', 'again'))
        AND (invite_sha256 IS NOT NULL) = (purpose = 'invite')
        AND (user_id IS NOT NULL) = (purpose IN ('link', 'password_link'))
        AND (session_id IS NOT NULL) = (purpose = 'link')
        AND (password_sha256 IS NOT NULL) = (purpose = 'password_link'))
);
CREATE INDEX sso_attempts_user ON sso_attempts (user_id) WHERE user_id IS NOT NULL;
CREATE INDEX sso_attempts_session ON sso_attempts (session_id) WHERE session_id IS NOT NULL;
CREATE INDEX sso_attempts_expires ON sso_attempts (expires_at);

-- The provider has answered, and the person has not yet said "yes, connect this one".
CREATE TABLE sso_pending_links (
    secret_sha256 BYTEA PRIMARY KEY CONSTRAINT sso_pending_links_secret_check CHECK (octet_length(secret_sha256) = 32),
    user_id UUID NOT NULL REFERENCES users ON DELETE CASCADE,
    -- Exactly one of the two says who asked: a session, or a password (as in `sso_attempts`).
    session_id UUID REFERENCES sessions ON UPDATE CASCADE ON DELETE CASCADE,
    password_sha256 BYTEA CONSTRAINT sso_pending_links_password_check CHECK (octet_length(password_sha256) = 32),
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL,
    sid TEXT,
    email TEXT,
    auth_time TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    CONSTRAINT sso_pending_links_shape CHECK (num_nonnulls(session_id, password_sha256) = 1)
);
CREATE INDEX sso_pending_links_user ON sso_pending_links (user_id);
CREATE INDEX sso_pending_links_session ON sso_pending_links (session_id) WHERE session_id IS NOT NULL;
CREATE INDEX sso_pending_links_expires ON sso_pending_links (expires_at);

-- Sessions that began at a provider. A session without a row here began with a password.
-- A session gets another id when the password changes (`renew_session`), so whatever points to one has
-- to follow it.
CREATE TABLE sso_sessions (
    session_id UUID PRIMARY KEY REFERENCES sessions ON UPDATE CASCADE ON DELETE CASCADE,
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL,
    sid TEXT, -- the provider's name for its own session
    auth_time TIMESTAMPTZ, -- when the person logged in there, if we asked for a new login; else NULL
    CONSTRAINT sso_sessions_identity_fkey FOREIGN KEY (issuer, subject)
        REFERENCES identities ON UPDATE CASCADE ON DELETE CASCADE
);
CREATE INDEX sso_sessions_identity ON sso_sessions (issuer, subject);
CREATE INDEX sso_sessions_sid ON sso_sessions (sid) WHERE sid IS NOT NULL;
