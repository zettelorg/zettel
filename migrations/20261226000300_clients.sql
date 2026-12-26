-- Through what a change came: a browser, an API token over REST, or an API token over MCP.
ALTER TABLE audit_log
    ADD COLUMN via TEXT NOT NULL DEFAULT 'session',
    ADD COLUMN token_id UUID,   -- no foreign key: the line outlives the token
    ADD COLUMN token_name TEXT, -- as it was then
    ADD CONSTRAINT audit_log_via_check CHECK (via IN ('session', 'rest', 'mcp')),
    ADD CONSTRAINT audit_log_token_check CHECK (
        (via = 'session') = (token_id IS NULL) AND (token_id IS NULL) = (token_name IS NULL)
    );
ALTER TABLE audit_log ALTER COLUMN via DROP DEFAULT;

-- What programs changed, for the person whose token it was. The workspace's log cannot hold it: a line
-- about a page would tell admins that a private page exists.
CREATE TABLE token_activity (
    workspace_id UUID NOT NULL,
    id UUID NOT NULL, -- UUIDv7, so the key is also the time order
    user_id UUID NOT NULL,
    token_id UUID NOT NULL, -- no foreign key: see above
    token_name TEXT NOT NULL,
    via TEXT NOT NULL,
    operation TEXT NOT NULL,
    subject_id UUID,
    was_space_id UUID,  -- a moved page: where it was. No foreign keys: that place may be gone
    was_parent_id UUID,
    outcome TEXT, -- NULL: begun, and nobody knows how it ended
    at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT token_activity_via_check CHECK (via IN ('rest', 'mcp')),
    CONSTRAINT token_activity_operation_check CHECK (char_length(operation) BETWEEN 1 AND 100),
    CONSTRAINT token_activity_outcome_check CHECK (char_length(outcome) BETWEEN 1 AND 50),
    CONSTRAINT token_activity_was_check CHECK (was_parent_id IS NULL OR was_space_id IS NOT NULL),
    CONSTRAINT token_activity_member_fkey FOREIGN KEY (workspace_id, user_id)
        REFERENCES memberships ON DELETE CASCADE
);
CREATE INDEX token_activity_user ON token_activity (user_id, workspace_id, id);
CREATE INDEX token_activity_at ON token_activity (at);

-- How much a token read, by day. Numbers only.
CREATE TABLE token_reads (
    workspace_id UUID NOT NULL,
    token_id UUID NOT NULL, -- no foreign key: see above
    day DATE NOT NULL,
    user_id UUID NOT NULL,
    token_name TEXT NOT NULL,
    pages INTEGER NOT NULL DEFAULT 0,
    searches INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (workspace_id, token_id, day),
    CONSTRAINT token_reads_counts_check CHECK (pages >= 0 AND searches >= 0),
    CONSTRAINT token_reads_member_fkey FOREIGN KEY (workspace_id, user_id)
        REFERENCES memberships ON DELETE CASCADE
);
CREATE INDEX token_reads_user ON token_reads (user_id, workspace_id, day);
CREATE INDEX token_reads_day ON token_reads (day);
