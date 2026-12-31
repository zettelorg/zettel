-- A database at the top of the space of the team: 1,500 rows, each fiftieth of them on a list of its own. `level` is a property of the
-- workspace that all 9,000 other pages have a value of, `note` and `size` are columns of the database alone.
CREATE TABLE base AS SELECT uuidv7() AS register, uuidv7() AS level, uuidv7() AS high, uuidv7() AS note, uuidv7() AS size, uuidv7() AS of, uuidv7() AS who;
INSERT INTO pages (workspace_id, id, space_id, position, access_list_id, title)
SELECT h.workspace, b.register, h.team, 'i000000001', h.team_list, 'Register' FROM here h, base b;
INSERT INTO databases (workspace_id, page_id) SELECT h.workspace, b.register FROM here h, base b;
INSERT INTO properties (workspace_id, id, name, type, database_id)
SELECT h.workspace, b.level, 'Level', 'select', NULL FROM here h, base b
UNION ALL SELECT h.workspace, b.note, 'Note', 'text', b.register FROM here h, base b
UNION ALL SELECT h.workspace, b.size, 'Size', 'number', b.register FROM here h, base b
UNION ALL SELECT h.workspace, b.who, 'Who', 'person', b.register FROM here h, base b
UNION ALL SELECT h.workspace, b.of, 'Of', 'relation', b.register FROM here h, base b;
-- Two that can be brought back.
INSERT INTO properties (workspace_id, id, name, type, database_id, deleted_at)
SELECT h.workspace, uuidv7(), 'Gone', 'text', NULL, now() - interval '1 day' FROM here h
UNION ALL SELECT h.workspace, uuidv7(), 'Gone', 'text', b.register, now() - interval '1 day' FROM here h, base b;
INSERT INTO property_options (workspace_id, property_id, id, name, color, position)
SELECT h.workspace, b.level, b.high, 'High', 'blue', 'a0' FROM here h, base b;
INSERT INTO database_columns (workspace_id, database_id, property_id, home, position)
SELECT p.workspace_id, b.register, p.id, p.home, 'a' || row_number() OVER (ORDER BY p.name)
  FROM base b, here h JOIN properties p ON p.workspace_id = h.workspace WHERE p.id IN (b.level, b.note, b.size, b.of, b.who, h.tags);
INSERT INTO database_views (workspace_id, id, database_id, name, position, setup, version)
SELECT h.workspace, uuidv7(), b.register, 'Table', 'a0', '{"layout": "table"}', uuidv7() FROM here h, base b;
CREATE TABLE entry AS SELECT n, uuidv7() AS id, uuidv7() AS list FROM generate_series(1, 1500) AS n;
INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title, created_by)
SELECT h.workspace, e.id, h.team, b.register, 'h' || lpad(e.n::text, 8, '0'), h.team_list, 'Entry ' || e.n, h.owner FROM here h, base b, entry e;
INSERT INTO access_lists (workspace_id, id, space_id, page_id)
SELECT h.workspace, e.list, h.team, e.id FROM here h, entry e WHERE e.n % 50 = 0;
UPDATE pages p SET access_list_id = e.list FROM entry e WHERE p.id = e.id AND e.n % 50 = 0;
INSERT INTO access_grants (workspace_id, access_list_id, user_id, level) SELECT h.workspace, e.list, h.owner, 40 FROM here h, entry e WHERE e.n % 50 = 0;
INSERT INTO property_values (workspace_id, page_id, property_id, slot, type, option_id, text_value, number_value, target_page_id)
SELECT h.workspace, s.id, b.level, '00000000-0000-0000-0000-000000000000'::uuid, 'select', b.high, NULL::text, NULL::float8, NULL::uuid
  FROM here h, base b, (SELECT id FROM sheet UNION ALL SELECT id FROM entry) s
UNION ALL SELECT h.workspace, e.id, b.note, '00000000-0000-0000-0000-000000000000'::uuid, 'text', NULL, 'Note ' || e.n, NULL, NULL FROM here h, base b, entry e
UNION ALL SELECT h.workspace, e.id, b.size, '00000000-0000-0000-0000-000000000000'::uuid, 'number', NULL, NULL, e.n, NULL FROM here h, base b, entry e
UNION ALL SELECT h.workspace, e.id, b.of, s.id, 'relation', NULL, NULL, NULL, s.id FROM here h, base b, entry e JOIN sheet s ON s.n = 5000 + e.n;
INSERT INTO property_values (workspace_id, page_id, property_id, slot, type, person_id)
SELECT h.workspace, e.id, b.who, p.id, 'person', p.id
  FROM here h, base b, entry e CROSS JOIN LATERAL (VALUES (h.owner), (h.member)) p (id) WHERE e.n % 3 = 0;
INSERT INTO property_values (workspace_id, page_id, property_id, slot, option_id)
SELECT h.workspace, e.id, h.tags, l.id, l.id FROM here h, entry e JOIN label l ON l.n = 1 WHERE e.n % 5 = 0;
INSERT INTO deleted_options (workspace_id, id, property_id, name, color)
SELECT h.workspace, uuidv7(), id, 'Once', 'grey' FROM here h, base b, LATERAL (VALUES (b.level), (b.note)) p (id);
