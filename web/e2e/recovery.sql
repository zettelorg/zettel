-- Two pages in General whose text is damaged on the disk, as `recovery.spec.ts` finds them. No screen
-- and no route can make one: the bytes of the document are not a document. Run by scripts/ci/e2e.sh
-- with `slug` set, after the workspace is claimed.
--
-- "Shopping" has what was read from it while it still could be read, two days ago. "Lost" has nothing.
\set ON_ERROR_STOP on
BEGIN;

CREATE TEMP TABLE place ON COMMIT DROP AS
SELECT s.workspace_id, s.id AS space_id, l.id AS list_id,
       (SELECT m.user_id FROM memberships m WHERE m.workspace_id = s.workspace_id
         ORDER BY m.joined_at, m.user_id LIMIT 1) AS first_member
  FROM workspaces w
  JOIN spaces s ON s.workspace_id = w.id AND s.name = 'General'
  JOIN access_lists l ON l.workspace_id = w.id AND l.space_id = s.id AND l.page_id IS NULL
 WHERE w.slug = :'slug';

DO $$ BEGIN
  IF (SELECT count(*) FROM place WHERE first_member IS NOT NULL) <> 1 THEN
    RAISE 'recovery: there is no such workspace, or it has no space General';
  END IF;
END $$;

CREATE TEMP TABLE damaged ON COMMIT DROP AS
SELECT uuidv7() AS id, title, position FROM (VALUES ('Shopping', 'x1'), ('Lost', 'x2')) AS page (title, position);

INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title, created_by)
SELECT place.workspace_id, damaged.id, place.space_id, NULL, damaged.position, place.list_id, damaged.title,
       place.first_member
  FROM damaged CROSS JOIN place;

-- What is stored in the place of each document is no document.
INSERT INTO page_doc (workspace_id, page_id, snapshot, snapshot_seq, schema_version)
SELECT place.workspace_id, damaged.id, 'something else'::bytea, 1, 1 FROM damaged CROSS JOIN place;

-- The blocks of the one, as the server made them from its document. An older version of the server made
-- them, so they are not taken for what the page holds now.
INSERT INTO page_projection (workspace_id, page_id, generation, seq, writer, projector_version, blocks,
                             search_text, projected_at)
SELECT place.workspace_id, damaged.id, 1, 1, gen_random_uuid(), 0,
       '[{"id": null, "indent": 0, "content": {"type": "heading", "level": "two",
          "text": [{"type": "text", "text": "For Saturday", "marks": []}]}},
         {"id": null, "indent": 0, "content": {"type": "bulleted",
          "text": [{"type": "text", "text": "Eggs", "marks": []}]}},
         {"id": null, "indent": 0, "content": {"type": "bulleted",
          "text": [{"type": "text", "text": "Flour, the ", "marks": []},
                   {"type": "text", "text": "strong", "marks": [{"type": "bold"}]},
                   {"type": "text", "text": " one", "marks": []}]}},
         {"id": null, "indent": 0, "content": {"type": "todo", "state": "done",
          "text": [{"type": "text", "text": "Ask Ben for the tin", "marks": []}]}}]'::jsonb,
       E'For Saturday\nEggs\nFlour, the strong one\nAsk Ben for the tin', now() - interval '2 days'
  FROM damaged CROSS JOIN place WHERE damaged.title = 'Shopping';

COMMIT;
