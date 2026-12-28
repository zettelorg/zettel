-- Who has edited a page, and through what: a person at a browser, or a program with one of their API tokens. The name of
-- a token is what it was called then, because it outlives the token.

-- NULL in `via`: a person at a browser, or an edit from before this was written down.
ALTER TABLE page_doc_update
    ADD COLUMN via TEXT CONSTRAINT page_doc_update_via_check CHECK (via IN ('rest', 'mcp')),
    ADD COLUMN token_name TEXT CONSTRAINT page_doc_update_token_check CHECK (token_name IS NULL OR via IS NOT NULL);

-- For each of `contributors`, in the same order. NULL: nobody has written it down. Whoever has typed and let a program
-- write is in there twice.
ALTER TABLE page_revision
    ADD COLUMN contributor_vias TEXT[],
    ADD COLUMN contributor_tokens TEXT[],
    ADD CONSTRAINT page_revision_contributors_check CHECK (
        cardinality(contributor_vias) = cardinality(contributors)
        AND cardinality(contributor_tokens) = cardinality(contributors)
    );

-- Whose edit `updated_at` is about. No foreign key, like `page_doc_update.author_id`.
ALTER TABLE pages
    ADD COLUMN edited_by UUID,
    ADD COLUMN edited_via TEXT CONSTRAINT pages_edited_via_check CHECK (edited_via IN ('rest', 'mcp', 'import')),
    ADD COLUMN edited_token TEXT CONSTRAINT pages_edited_token_check CHECK (edited_token IS NULL OR edited_via IN ('rest', 'mcp'));

-- As far as it is known: a page that nobody has edited since it was made, and one whose last edit is still in its log.
UPDATE pages p
   SET edited_by = CASE WHEN p.updated_at = p.created_at THEN p.created_by ELSE (
           SELECT u.author_id FROM page_doc_update u
            WHERE u.workspace_id = p.workspace_id AND u.page_id = p.id AND u.created_at = p.updated_at
              AND u.author_id IS NOT NULL
            ORDER BY u.generation DESC, u.seq DESC LIMIT 1) END;

UPDATE pages p SET edited_via = 'import'
  FROM import_items i
 WHERE i.workspace_id = p.workspace_id AND i.page_id = p.id AND i.state IN ('imported', 'failed')
   AND p.updated_at = p.created_at;
