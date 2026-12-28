-- Which providers of language models the server may use, which workspace uses which, and what of it a provider may
-- get. Without a row in `ai_workspaces` nothing of a workspace goes to anybody.

CREATE TABLE ai_connections (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL,
    provider TEXT NOT NULL,
    address TEXT NOT NULL,
    origin TEXT NOT NULL, -- scheme, name and port of the address: what people agree to, and what the key is for
    key_sealed BYTEA, -- nonce, ciphertext and tag. Only the server can open it, with ZETTEL_SECRET_KEY. NULL: no key
    -- Which workspaces may choose it. 'made_by_admins': each that an admin of the server made
    -- (workspaces.made_by_admin), also one that comes later, and no other. 'chosen': those in ai_connection_workspaces
    reach TEXT NOT NULL,
    person_daily_tokens BIGINT NOT NULL,
    workspace_daily_tokens BIGINT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ai_connections_name_check CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 100),
    CONSTRAINT ai_connections_provider_check CHECK (provider IN ('claude', 'compatible')),
    CONSTRAINT ai_connections_reach_check CHECK (reach IN ('made_by_admins', 'chosen')),
    CONSTRAINT ai_connections_address_check CHECK (char_length(address) BETWEEN 1 AND 500),
    CONSTRAINT ai_connections_origin_check CHECK (starts_with(address, origin) AND origin ~ '^https?://[^/@?#]+$'),
    CONSTRAINT ai_connections_key_check CHECK (octet_length(key_sealed) BETWEEN 29 AND 4000),
    CONSTRAINT ai_connections_person_check CHECK (person_daily_tokens BETWEEN 1 AND 4294967295),
    CONSTRAINT ai_connections_workspace_check CHECK (workspace_daily_tokens BETWEEN 1 AND 4294967295)
);

-- The models that may be used, as an admin chose them.
CREATE TABLE ai_models (
    connection_id UUID NOT NULL REFERENCES ai_connections ON DELETE CASCADE,
    model TEXT NOT NULL,
    tools TEXT NOT NULL, -- whether it can look things up
    context_tokens BIGINT, -- how much it reads at once. NULL: nobody said so
    PRIMARY KEY (connection_id, model),
    CONSTRAINT ai_models_model_check CHECK (char_length(model) BETWEEN 1 AND 200),
    CONSTRAINT ai_models_tools_check CHECK (tools IN ('yes', 'no', 'unknown')),
    CONSTRAINT ai_models_context_check CHECK (context_tokens BETWEEN 1 AND 4294967295)
);

-- The workspaces of a connection whose reach is 'chosen'. A workspace that somebody made who was no admin of the
-- server has a connection only by a row here.
CREATE TABLE ai_connection_workspaces (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    connection_id UUID NOT NULL REFERENCES ai_connections ON DELETE CASCADE,
    PRIMARY KEY (workspace_id, connection_id)
);
CREATE INDEX ai_connection_workspaces_connection ON ai_connection_workspaces (connection_id);

-- A workspace that has the assistant. It goes when the model does, and when the workspace may not choose the
-- connection any more.
CREATE TABLE ai_workspaces (
    workspace_id UUID PRIMARY KEY REFERENCES workspaces ON DELETE CASCADE,
    connection_id UUID NOT NULL,
    model TEXT NOT NULL,
    CONSTRAINT ai_workspaces_model_fkey FOREIGN KEY (connection_id, model) REFERENCES ai_models ON DELETE CASCADE
);
CREATE INDEX ai_workspaces_model ON ai_workspaces (connection_id, model);

-- Who has agreed that what they ask, and what the assistant looks up for it, goes to which address.
CREATE TABLE ai_agreements (
    workspace_id UUID NOT NULL,
    user_id UUID NOT NULL,
    origin TEXT NOT NULL,
    agreed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, user_id, origin),
    CONSTRAINT ai_agreements_origin_check CHECK (char_length(origin) BETWEEN 1 AND 500),
    CONSTRAINT ai_agreements_member_fkey FOREIGN KEY (workspace_id, user_id)
        REFERENCES memberships ON DELETE CASCADE
);

-- Whether the assistant may read the pages of a space. A team space is open and a private one waits for its owner.
-- Whoever forgets to say it makes a closed one.
ALTER TABLE spaces
    ADD COLUMN assistant TEXT NOT NULL DEFAULT 'closed',
    ADD CONSTRAINT spaces_assistant_check CHECK (assistant IN ('open', 'closed'));
UPDATE spaces SET assistant = 'open' WHERE kind = 'team';

ALTER TABLE done_changes
    DROP CONSTRAINT done_changes_made_kind_check,
    ADD CONSTRAINT done_changes_made_kind_check CHECK (made_kind IN (
        'page', 'copy', 'space', 'group', 'workspace', 'file', 'files', 'tag', 'import', 'invite', 'token',
        'public_link', 'ai_connection'
    )),
    -- A connection is in no workspace.
    DROP CONSTRAINT done_changes_made_check,
    ADD CONSTRAINT done_changes_made_check CHECK (num_nulls(made_kind, made_id, made_count) IN (0, 3)
        AND (made_in IS NULL) = (made_kind IS NULL OR made_kind = 'ai_connection'));
