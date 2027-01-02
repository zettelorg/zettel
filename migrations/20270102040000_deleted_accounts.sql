-- The row of a deleted account stays, because what the person did among others refers to it: pages, comments, versions and
-- both logs. Nothing in it says who they were.
ALTER TABLE users
    ADD COLUMN deleted_at TIMESTAMPTZ,
    -- As `delete_account` in `crates/db/src/identity/deleting.rs` writes it.
    ADD CONSTRAINT users_deleted_check CHECK (
        deleted_at IS NULL
        OR (email = id::text || '@deleted.invalid' AND display_name = 'Deleted person'
            AND password_hash IS NULL AND instance_role = 'user' AND let_in IS NULL
            AND disabled_at IS NOT NULL AND NOT disabled_by_provider));
CREATE INDEX users_deleted ON users (id) WHERE deleted_at IS NOT NULL;

-- When what a deleted account left behind goes for good: the pages of its private space that are in the trash, and a
-- workspace that had nobody else in it.
ALTER TABLE spaces
    ADD COLUMN goes_at TIMESTAMPTZ,
    ADD CONSTRAINT spaces_goes_check CHECK (goes_at IS NULL OR kind = 'private');
CREATE INDEX spaces_goes ON spaces (goes_at) WHERE goes_at IS NOT NULL;
ALTER TABLE workspaces ADD COLUMN goes_at TIMESTAMPTZ;
CREATE INDEX workspaces_goes ON workspaces (goes_at) WHERE goes_at IS NOT NULL;
