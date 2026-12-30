-- Fills workspace `a` of a `World` with a `PageWorld`, as one that people have used for a while. `here` has the ids that it goes on from.
-- Each table stays below the 30,000 rows from which on ANALYZE looks at some of them only: so Postgres knows the same
-- of them each time.
INSERT INTO users (id, email, display_name, let_in)
SELECT uuidv7(), 'p' || n || '@example.org', 'Person ' || n, 'as_member' FROM generate_series(1, 60) AS n;
CREATE TABLE person AS SELECT id, substr(split_part(email, '@', 1), 2)::int AS n FROM users WHERE display_name LIKE 'Person %';
INSERT INTO memberships (workspace_id, user_id, role)
SELECT h.workspace, p.id, CASE WHEN p.n <= 50 THEN 'member' ELSE 'guest' END FROM here h, person p;

CREATE TABLE team AS SELECT n, uuidv7() AS id FROM generate_series(1, 8) AS n;
INSERT INTO groups (workspace_id, id, name) SELECT h.workspace, t.id, 'Team ' || t.n FROM here h, team t;
INSERT INTO group_members (workspace_id, group_id, user_id)
SELECT h.workspace, t.id, p.id FROM here h, team t, person p WHERE (p.n * 7 + t.n * 3) % 5 = 0
UNION ALL SELECT h.workspace, t.id, h.member FROM here h, team t WHERE t.n <= 2
UNION ALL SELECT h.workspace, t.id, h.guest FROM here h, team t WHERE t.n = 3;

-- Ten more team spaces, six of them for everyone and the others for teams, and a private one for each member.
CREATE TABLE room AS
SELECT n, uuidv7() AS id, uuidv7() AS list, NULL::uuid AS owner FROM generate_series(1, 10) AS n
UNION ALL SELECT p.n + 100, uuidv7(), uuidv7(), p.id FROM person p WHERE p.n <= 50;
INSERT INTO spaces (workspace_id, id, kind, name, owner_id, position)
SELECT h.workspace, r.id, CASE WHEN r.owner IS NULL THEN 'team' ELSE 'private' END, 'Room ' || r.n, r.owner,
       'h' || lpad(r.n::text, 8, '0') FROM here h, room r;
INSERT INTO access_lists (workspace_id, id, space_id) SELECT h.workspace, r.list, r.id FROM here h, room r;
INSERT INTO access_grants (workspace_id, access_list_id, user_id, group_id, level)
SELECT h.workspace, r.list, r.owner, NULL::uuid, 40 FROM here h, room r WHERE r.n > 100
UNION ALL SELECT h.workspace, r.list, NULL::uuid, NULL::uuid, 30 FROM here h, room r WHERE r.n <= 6
UNION ALL SELECT h.workspace, r.list, h.owner, NULL::uuid, 40 FROM here h, room r WHERE r.n <= 10
UNION ALL SELECT h.workspace, r.list, NULL::uuid, t.id, 20 FROM here h, room r JOIN team t ON t.n = r.n - 6 WHERE r.n BETWEEN 7 AND 10;

-- 9,000 pages: 6,000 in the space of the team, the first 300 at its top, 2,000 in the closed one, 1,000 at the top of the others.
CREATE TABLE sheet AS
SELECT k AS n, uuidv7() AS id,
       CASE WHEN k <= 6000 THEN h.team WHEN k <= 8000 THEN h.closed ELSE r.id END AS space,
       CASE WHEN k <= 6000 THEN h.team_list WHEN k <= 8000 THEN h.closed_list ELSE r.list END AS list
  FROM generate_series(1, 9000) AS k CROSS JOIN here h LEFT JOIN room r ON r.n = k % 10 + 1;
CREATE UNIQUE INDEX ON sheet (n);
INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title, created_by, edited_by)
SELECT h.workspace, s.id, s.space, up.id, 'h' || lpad(s.n::text, 8, '0'), s.list, 'Sheet ' || s.n, h.owner, h.member
  FROM here h, sheet s
  LEFT JOIN sheet up ON up.n = CASE WHEN s.n BETWEEN 301 AND 6000 THEN (s.n - 1) / 10
                                    WHEN s.n BETWEEN 6101 AND 8000 THEN 6000 + (s.n - 6001) / 20 END;

-- 300 of them have a list of their own: every other one stands alone. None has a page below it.
CREATE TABLE own AS SELECT s.n, s.id, s.space, s.list AS above, uuidv7() AS list FROM sheet s
 WHERE s.n BETWEEN 5000 AND 5999 AND s.n % 5 = 0 OR s.n BETWEEN 7000 AND 7999 AND s.n % 10 = 0;
INSERT INTO access_lists (workspace_id, id, space_id, page_id, inherits_from)
SELECT h.workspace, o.list, o.space, o.id, CASE WHEN o.n % 20 < 10 THEN o.above END FROM here h, own o;
UPDATE pages p SET access_list_id = o.list FROM own o WHERE p.id = o.id;
UPDATE sheet s SET list = o.list FROM own o WHERE o.id = s.id;
INSERT INTO access_grants (workspace_id, access_list_id, user_id, group_id, level)
SELECT h.workspace, o.list, h.owner, NULL::uuid, 40 FROM here h, own o
UNION ALL SELECT h.workspace, o.list, NULL::uuid, t.id, 10 + 10 * (o.n % 4) FROM here h, own o JOIN team t ON t.n = o.n / 5 % 8 + 1
UNION ALL SELECT h.workspace, o.list, p.id, NULL::uuid, 40 FROM here h, own o JOIN person p ON p.n = o.n / 5 % 60 + 1;

INSERT INTO page_visits (workspace_id, user_id, page_id, visited_at)
SELECT h.workspace, w.id, s.id, now() - s.n * interval '1 minute'
  FROM here h CROSS JOIN LATERAL (VALUES (h.owner), (h.member), (h.guest)) AS w (id) JOIN sheet s ON s.n % 11 = 0;
INSERT INTO page_favorites (workspace_id, user_id, page_id, position)
SELECT h.workspace, w.id, s.id, 'h' || lpad(s.n::text, 8, '0')
  FROM here h CROSS JOIN LATERAL (VALUES (h.owner), (h.member)) AS w (id) JOIN sheet s ON s.n % 200 = 0;

-- Thirty tags. The first is on every third page, and the last ten only in the closed space.
CREATE TABLE label AS SELECT n, uuidv7() AS id FROM generate_series(1, 30) AS n;
INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
SELECT h.workspace, h.tags, l.id, 'Label ' || l.n, 'blue', 'h' || lpad(l.n::text, 8, '0') FROM here h, label l;
INSERT INTO property_values (workspace_id, page_id, property_id, slot, option_id)
SELECT h.workspace, s.id, h.tags, l.id, l.id FROM here h, label l JOIN sheet s ON
       CASE WHEN l.n = 1 THEN s.n % 3 = 0 WHEN l.n <= 20 THEN s.n % 97 = l.n ELSE s.n BETWEEN 6001 AND 8000 AND s.n % 9 = l.n % 9 END;

-- A page that many link to, the text of all, files of one, and what is said about them.
INSERT INTO page_link (workspace_id, source_page_id, target_page_id)
SELECT h.workspace, s.id, t.id FROM here h, sheet s JOIN sheet t ON t.n = CASE WHEN s.n % 3 = 0 THEN 7 ELSE s.n / 2 + 1 END WHERE s.id <> t.id;
INSERT INTO page_projection (workspace_id, page_id, generation, seq, writer, projector_version, blocks, search_text)
SELECT h.workspace, s.id, 1, 1, uuidv7(), 1, '[]', repeat('some words ', 20) FROM here h, sheet s;
CREATE TABLE talk AS SELECT n, uuidv7() AS id, s.id AS page FROM generate_series(1, 2000) AS n
  JOIN sheet s USING (n) UNION ALL SELECT 2000 + more, uuidv7(), s.id FROM generate_series(1, 100) AS more JOIN sheet s ON s.n = 7;
INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by) SELECT h.workspace, t.id, t.page, 'page', h.owner FROM here h, talk t;
CREATE TABLE line AS SELECT row_number() OVER () AS n, uuidv7() AS id, t.id AS talk, t.page FROM talk t, generate_series(1, 3);
INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, body)
SELECT h.workspace, l.id, l.page, l.talk, p.id, '[{"type": "text", "text": "Yes."}]' FROM here h, line l JOIN person p ON p.n = l.n % 60 + 1;
INSERT INTO notifications (workspace_id, id, user_id, kind, page_id, thread_id, comment_id, actor_id)
SELECT h.workspace, uuidv7(), w.id, 'reply', l.page, l.talk, l.id, p.id
  FROM here h CROSS JOIN LATERAL (VALUES (h.owner), (h.member), (h.guest)) AS w (id) JOIN line l ON l.n % 2 = 0
  JOIN person p ON p.n = l.n % 60 + 1;

INSERT INTO public_links (workspace_id, id, page_id, secret_sha256, shows, kept_by)
SELECT h.workspace, uuidv7(), s.id, sha256(s.id::text::bytea), CASE WHEN s.n % 2 = 0 THEN 'page' ELSE 'page_and_below' END, h.owner
  FROM here h, sheet s WHERE s.n % 77 = 0 AND s.n < 6000;
INSERT INTO token_activity (workspace_id, id, user_id, token_id, token_name, via, operation, subject_id, outcome, at)
SELECT h.workspace, uuidv7(- n * interval '1 minute'), w.id, h.token, 'Script', 'mcp', 'change_page', h.root, 'done', now() - n * interval '1 minute'
  FROM here h CROSS JOIN LATERAL (SELECT h.owner AS id, 4000 AS most UNION ALL SELECT h.member, 4000 UNION ALL SELECT p.id, 80 FROM person p) AS w,
       generate_series(1, w.most) AS n;
INSERT INTO audit_log (workspace_id, id, actor_id, action, subject_id, detail, at, via)
SELECT h.workspace, uuidv7(- n * interval '1 minute'), h.owner, 'page_version_restored', h.root, NULL, now() - n * interval '1 minute', 'session' FROM here h, generate_series(1, 4000) AS n;

-- 400 pages in the trash, which went there forty at a time.
CREATE TABLE bin AS SELECT n, uuidv7() AS id FROM generate_series(1, 400) AS n;
INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title, trashed_at, trash_root_id, trashed_by)
SELECT h.workspace, b.id, h.team, up.id, 'h1' || lpad(b.n::text, 7, '0'), h.team_list, 'Bin ' || b.n, now() - b.n * interval '1 minute',
       coalesce(up.id, b.id), h.member
  FROM here h, bin b LEFT JOIN bin up ON up.n = (b.n - 1) / 40 * 40 + 1 AND b.n % 40 <> 1;

-- The document of each page, and the marks of a few threads that are gone, which the server takes off by itself.
INSERT INTO page_doc (workspace_id, page_id, snapshot_seq, schema_version) SELECT h.workspace, s.id, 1, 1 FROM here h, sheet s
ON CONFLICT DO NOTHING;
INSERT INTO comment_marks_left (workspace_id, page_id, thread_id, deleted_by)
SELECT h.workspace, s.id, uuidv7(), h.owner FROM here h, sheet s WHERE s.n <= 300;

-- The rows of a statement that a test has put together, each as text.
CREATE FUNCTION answer(statement text) RETURNS SETOF text LANGUAGE plpgsql SET jit = off AS $$
DECLARE line record;
BEGIN
  FOR line IN EXECUTE statement LOOP RETURN NEXT line::text; END LOOP;
END $$;
