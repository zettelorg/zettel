-- Whoever is mentioned in the text of a page is told of it, once.

-- Whether what an entry adds is new on the page: an entry that brings a version back is not, and none from before
-- this was written down is.
ALTER TABLE page_doc_update ADD COLUMN is_new BOOLEAN NOT NULL DEFAULT FALSE;

-- A row stays as long as its page, also when its mention is taken out of the text: it is what is known of the mention,
-- so that nobody is told of it a second time when it comes back.
ALTER TABLE page_mentions
    ADD COLUMN state TEXT NOT NULL DEFAULT 'quiet'
        CONSTRAINT page_mentions_state_check CHECK (state IN ('waiting', 'told', 'quiet')),
    -- Whether the text has it, as it was read last.
    ADD COLUMN stands BOOLEAN NOT NULL DEFAULT TRUE,
    -- When its person is told, if it stands then and they can open the page. If they cannot, it is moved on.
    ADD COLUMN due_at TIMESTAMPTZ,
    -- After that nobody waits any more for its person to be let in.
    ADD COLUMN waits_until TIMESTAMPTZ,
    -- Who wrote it, and with which program, as in `page_doc_update`. Of one that nobody is told of it is not kept.
    ADD COLUMN author_id UUID,     -- no foreign key
    ADD COLUMN via TEXT CONSTRAINT page_mentions_via_check CHECK (via IN ('rest', 'mcp')),
    ADD COLUMN token_name TEXT,
    ADD CONSTRAINT page_mentions_due_check CHECK ((due_at IS NOT NULL) = (state = 'waiting' AND stands)),
    ADD CONSTRAINT page_mentions_until_check CHECK ((waits_until IS NOT NULL) = (state = 'waiting')),
    ADD CONSTRAINT page_mentions_author_check CHECK ((author_id IS NULL) = (state = 'quiet')),
    ADD CONSTRAINT page_mentions_program_check CHECK (via IS NULL OR author_id IS NOT NULL),
    ADD CONSTRAINT page_mentions_token_check CHECK (token_name IS NULL OR via IS NOT NULL);
CREATE INDEX page_mentions_due ON page_mentions (due_at) WHERE due_at IS NOT NULL;
-- What one writer has told one person of one page, which their inbox shows as one entry.
CREATE INDEX notifications_same_page ON notifications (workspace_id, user_id, page_id, actor_id, id)
    WHERE mention_id IS NOT NULL;

-- Nobody is told of what a page has already.
INSERT INTO page_mentions (workspace_id, page_id, mention_id, user_id)
SELECT DISTINCT ON (p.workspace_id, p.page_id, m ->> 'id') p.workspace_id, p.page_id, m ->> 'id', (m ->> 'user_id')::uuid
  FROM page_projection p
 CROSS JOIN LATERAL jsonb_path_query(p.blocks,
       'strict $.** ? (@.type == "mention" && @.id.type() == "string" && @.user_id.type() == "string")', '{}', TRUE) AS m
ON CONFLICT DO NOTHING;
