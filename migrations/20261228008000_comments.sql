-- Comments on pages, the mentions of people in the text of a page, and what each person is told about both.
-- Stored are ids only: the names of people, the titles of pages and the words of the text are looked up for
-- whoever reads, as they may read them then.

-- A conversation about a page, or about some words of it.
CREATE TABLE comment_threads (
    workspace_id UUID NOT NULL,
    id UUID NOT NULL,
    page_id UUID NOT NULL,
    -- 'page': about the whole page, for good. 'text': some words carry its mark. 'detached': it was about words,
    -- and none carry its mark.
    anchor TEXT NOT NULL CONSTRAINT comment_threads_anchor_check CHECK (anchor IN ('page', 'text', 'detached')),
    -- The stored entry of the page that put the mark on. NULL: no mark was ever stored.
    marked_generation INTEGER,
    marked_seq BIGINT,
    -- The words that carried the mark when the page was last read with it. Text of the page: only its readers
    -- get it.
    quote TEXT CONSTRAINT comment_threads_quote_check CHECK (char_length(quote) BETWEEN 1 AND 200),
    state TEXT NOT NULL DEFAULT 'open' CONSTRAINT comment_threads_state_check CHECK (state IN ('open', 'resolved')),
    resolved_by UUID,          -- no foreign key, like `page_doc_update.author_id`
    resolved_at TIMESTAMPTZ,
    created_by UUID NOT NULL,  -- no foreign key
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, id),
    -- So that a comment is on the page of its thread.
    CONSTRAINT comment_threads_page_key UNIQUE (workspace_id, page_id, id),
    CONSTRAINT comment_threads_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE,
    CONSTRAINT comment_threads_marked_check CHECK ((marked_seq IS NULL) = (marked_generation IS NULL)),
    CONSTRAINT comment_threads_page_anchor_check CHECK (anchor <> 'page' OR (marked_seq IS NULL AND quote IS NULL)),
    CONSTRAINT comment_threads_text_anchor_check CHECK (anchor <> 'text' OR marked_seq IS NOT NULL),
    CONSTRAINT comment_threads_resolved_check CHECK ((state = 'resolved') = (resolved_at IS NOT NULL)),
    CONSTRAINT comment_threads_resolver_check CHECK (resolved_by IS NULL OR state = 'resolved')
);
CREATE INDEX comment_threads_page ON comment_threads (page_id, state, id);

-- A thread has at least one comment. Nothing here can say that: the functions that write both tables hold it.
CREATE TABLE comments (
    workspace_id UUID NOT NULL,
    id UUID NOT NULL,          -- UUIDv7: the order within a thread
    page_id UUID NOT NULL,
    thread_id UUID NOT NULL,
    author_id UUID NOT NULL,   -- no foreign key
    -- NULL in `via`: a person at a browser. As in `page_doc_update`.
    via TEXT CONSTRAINT comments_via_check CHECK (via IN ('rest', 'mcp')),
    token_name TEXT CONSTRAINT comments_token_check CHECK (token_name IS NULL OR via IS NOT NULL),
    -- One line of text with its marks, mentions and links.
    body JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    edited_at TIMESTAMPTZ,
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT comments_thread_fkey FOREIGN KEY (workspace_id, page_id, thread_id)
        REFERENCES comment_threads (workspace_id, page_id, id) ON DELETE CASCADE
);
-- With the page first, as in the key that it serves, and so that the comments of a page can go with it.
CREATE INDEX comments_thread ON comments (page_id, thread_id, id);
CREATE INDEX comments_author ON comments (author_id);

-- The mentions of people that the text of a page has. A row that is new is a new mention.
CREATE TABLE page_mentions (
    workspace_id UUID NOT NULL,
    page_id UUID NOT NULL,
    -- The id that the mention has in the text.
    mention_id TEXT NOT NULL CONSTRAINT page_mentions_id_check CHECK (char_length(mention_id) BETWEEN 1 AND 200),
    user_id UUID NOT NULL,     -- no foreign key
    PRIMARY KEY (workspace_id, page_id, mention_id),
    CONSTRAINT page_mentions_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE
);

-- Something that one person is told. What it shows is looked up when it is read.
CREATE TABLE notifications (
    workspace_id UUID NOT NULL,
    id UUID NOT NULL,          -- UUIDv7: the order in which a person reads them
    user_id UUID NOT NULL,
    kind TEXT NOT NULL CONSTRAINT notifications_kind_check
        CHECK (kind IN ('page_mention', 'comment_mention', 'reply', 'page_comment')),
    page_id UUID NOT NULL,
    thread_id UUID,
    comment_id UUID,
    mention_id TEXT,
    actor_id UUID,             -- who did it. NULL: nobody can say. No foreign key
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    read_at TIMESTAMPTZ,
    PRIMARY KEY (workspace_id, id),
    -- Whoever leaves the workspace is told nothing about it any more.
    CONSTRAINT notifications_member_fkey FOREIGN KEY (workspace_id, user_id) REFERENCES memberships ON DELETE CASCADE,
    CONSTRAINT notifications_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE,
    CONSTRAINT notifications_comment_fkey FOREIGN KEY (workspace_id, comment_id) REFERENCES comments ON DELETE CASCADE,
    CONSTRAINT notifications_mention_check CHECK ((kind = 'page_mention') = (mention_id IS NOT NULL)),
    CONSTRAINT notifications_comment_check CHECK ((kind = 'page_mention') = (comment_id IS NULL)),
    CONSTRAINT notifications_thread_check CHECK ((comment_id IS NULL) = (thread_id IS NULL))
);
-- Nobody is told twice of one comment, or of one mention.
CREATE UNIQUE INDEX notifications_comment ON notifications (user_id, comment_id) WHERE comment_id IS NOT NULL;
CREATE UNIQUE INDEX notifications_mention ON notifications (user_id, page_id, mention_id) WHERE mention_id IS NOT NULL;
CREATE INDEX notifications_inbox ON notifications (user_id, id DESC);
CREATE INDEX notifications_age ON notifications (created_at);
-- So that a comment or a page can go without reading every notification of its workspace.
CREATE INDEX notifications_about ON notifications (comment_id) WHERE comment_id IS NOT NULL;
CREATE INDEX notifications_page ON notifications (page_id);

-- What a change can have made since then.
ALTER TABLE done_changes
    DROP CONSTRAINT done_changes_made_kind_check,
    ADD CONSTRAINT done_changes_made_kind_check CHECK (made_kind IN (
        'page', 'copy', 'space', 'group', 'workspace', 'file', 'files', 'tag', 'import', 'invite', 'token',
        'public_link', 'ai_connection', 'thread', 'comment'
    ));
