-- Every table below except `workspaces` is a tenant table: it has `workspace_id NOT NULL`, and a
-- foreign key to another tenant table always includes it, so no row can point into another
-- workspace. `crates/db/tests/catalog.rs` enforces both.

CREATE TABLE workspaces (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL,
    slug TEXT NOT NULL,
    created_by UUID REFERENCES users ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT workspaces_slug_key UNIQUE (slug),
    CONSTRAINT workspaces_name_check CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 100),
    CONSTRAINT workspaces_slug_check CHECK (slug ~ '^[a-z0-9]([a-z0-9-]{0,46}[a-z0-9])?$')
);
CREATE INDEX workspaces_created_by ON workspaces (created_by);

CREATE TABLE memberships (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    -- RESTRICT, not CASCADE: deleting an account must not remove a workspace's last owner unseen.
    user_id UUID NOT NULL REFERENCES users ON DELETE RESTRICT,
    role TEXT NOT NULL CONSTRAINT memberships_role_check CHECK (role IN ('owner', 'admin', 'member', 'guest')),
    joined_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, user_id)
);
CREATE INDEX memberships_user ON memberships (user_id);

CREATE TABLE groups (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id UUID NOT NULL,
    name TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT groups_name_check CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 100)
);
CREATE UNIQUE INDEX groups_name_key ON groups (workspace_id, lower(name));

CREATE TABLE group_members (
    workspace_id UUID NOT NULL,
    group_id UUID NOT NULL,
    user_id UUID NOT NULL,
    PRIMARY KEY (workspace_id, group_id, user_id),
    CONSTRAINT group_members_group_fkey FOREIGN KEY (workspace_id, group_id) REFERENCES groups ON DELETE CASCADE,
    CONSTRAINT group_members_member_fkey FOREIGN KEY (workspace_id, user_id) REFERENCES memberships ON DELETE CASCADE
);
CREATE INDEX group_members_user ON group_members (workspace_id, user_id);

CREATE TABLE invites (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id UUID NOT NULL,
    token_sha256 BYTEA NOT NULL,
    role TEXT NOT NULL CONSTRAINT invites_role_check CHECK (role IN ('admin', 'member', 'guest')),
    label TEXT NOT NULL DEFAULT '', -- a note for the admin list ("Ana"); never an identity check
    created_by UUID REFERENCES users ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    accepted_at TIMESTAMPTZ,
    accepted_by UUID REFERENCES users ON DELETE SET NULL,
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT invites_token_key UNIQUE (token_sha256),
    CONSTRAINT invites_token_check CHECK (octet_length(token_sha256) = 32),
    CONSTRAINT invites_label_check CHECK (char_length(label) <= 100),
    CONSTRAINT invites_accepted_check CHECK (accepted_by IS NULL OR accepted_at IS NOT NULL)
);
CREATE INDEX invites_created_by ON invites (created_by);
CREATE INDEX invites_accepted_by ON invites (accepted_by);

CREATE TABLE api_tokens (
    workspace_id UUID NOT NULL,
    id UUID NOT NULL,
    user_id UUID NOT NULL,
    name TEXT NOT NULL,
    token_sha256 BYTEA NOT NULL,
    last_four TEXT NOT NULL,
    scope TEXT NOT NULL CONSTRAINT api_tokens_scope_check CHECK (scope IN ('read', 'write', 'full', 'admin')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT api_tokens_token_key UNIQUE (token_sha256),
    CONSTRAINT api_tokens_token_check CHECK (octet_length(token_sha256) = 32),
    CONSTRAINT api_tokens_name_check CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 100),
    CONSTRAINT api_tokens_last_four_check CHECK (char_length(last_four) = 4),
    -- Leaving the workspace deletes the person's tokens for it.
    CONSTRAINT api_tokens_member_fkey FOREIGN KEY (workspace_id, user_id) REFERENCES memberships ON DELETE CASCADE
);
CREATE INDEX api_tokens_user ON api_tokens (workspace_id, user_id);

CREATE TABLE audit_log (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id UUID NOT NULL, -- UUIDv7, so the key is also the time order
    actor_id UUID REFERENCES users ON DELETE SET NULL,
    action TEXT NOT NULL,
    subject_id UUID,
    detail TEXT CONSTRAINT audit_log_detail_check CHECK (char_length(detail) <= 1000),
    at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, id)
);
CREATE INDEX audit_log_actor ON audit_log (actor_id);
