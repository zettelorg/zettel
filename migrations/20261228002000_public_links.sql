-- Public links: an address by which anybody reads a page, without an account.
--
-- Whether a link still opens anything is decided by each request, from who keeps it and what they may do with
-- the page now (`crates/db/src/public/visitor.rs`). A row that is still here says nothing by itself.

-- Off: no links are made, and there are none. The admins of the workspace decide.
ALTER TABLE workspaces ADD COLUMN public_links BOOLEAN NOT NULL DEFAULT TRUE;

CREATE TABLE public_links (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id UUID NOT NULL,
    page_id UUID NOT NULL,
    secret_sha256 BYTEA NOT NULL,
    shows TEXT NOT NULL CONSTRAINT public_links_shows_check CHECK (shows IN ('page', 'page_and_below')),
    ends_at TIMESTAMPTZ, -- NULL: it does not end by itself
    made_by UUID REFERENCES users ON DELETE SET NULL,
    made_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Whoever made it, or changed it last. It lasts as long as they have full access to the page. There is no
    -- key to `memberships`, which would take the row away without a line in the log.
    kept_by UUID NOT NULL REFERENCES users ON DELETE CASCADE,
    opened INTEGER NOT NULL DEFAULT 0 CONSTRAINT public_links_opened_check CHECK (opened >= 0),
    last_opened_at TIMESTAMPTZ,
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT public_links_page_key UNIQUE (page_id, workspace_id),
    CONSTRAINT public_links_secret_key UNIQUE (secret_sha256),
    CONSTRAINT public_links_secret_check CHECK (octet_length(secret_sha256) = 32),
    CONSTRAINT public_links_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE
);
CREATE INDEX public_links_made_by ON public_links (made_by);
CREATE INDEX public_links_kept_by ON public_links (kept_by);
CREATE INDEX public_links_ends_at ON public_links (ends_at) WHERE ends_at IS NOT NULL;

-- What a change can have made since then.
ALTER TABLE done_changes
    DROP CONSTRAINT done_changes_made_kind_check,
    ADD CONSTRAINT done_changes_made_kind_check CHECK (made_kind IN (
        'page', 'copy', 'space', 'group', 'workspace', 'file', 'files', 'tag', 'import', 'invite', 'token', 'public_link'
    ));
