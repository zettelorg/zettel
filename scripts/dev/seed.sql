-- Fills a workspace with made-up people, spaces and pages, to try things out at the size of a real one.
-- For psql, which `mise run dev:seed` runs in the `dev:db` container:
--
--   -v slug=family        the workspace, which has to exist
--   -v pages=10000        how many pages, in five new spaces, ten below each page
--   -v restricted=200     how many of them stand alone, with everything below them
--   -v members=20         how many new members, who cannot sign in
--
-- The member who was there first may read everything but every other restricted page. They get 200 recent
-- pages, and ten favourites unless they have some. It can run again, and then adds the same once more.
-- 100,000 pages take a few seconds.

\set ON_ERROR_STOP on
\if :{?slug} \else
  \warn 'seed: which workspace? Pass -v slug=<its address>'
  SELECT 1 / 0 AS "no workspace";
\endif
\if :{?pages} \else \set pages 10000
\endif
\if :{?restricted} \else \set restricted 200
\endif
\if :{?members} \else \set members 20
\endif

BEGIN;

CREATE TEMP TABLE seed ON COMMIT DROP AS
SELECT w.id AS workspace_id,
       (SELECT m.user_id FROM memberships m WHERE m.workspace_id = w.id ORDER BY m.joined_at, m.user_id LIMIT 1)
         AS first_member,
       -- The new ones come after those: at `c000` and so on, where the server only gets after 3,900 spaces.
       (SELECT count(*) FROM spaces s WHERE s.workspace_id = w.id AND s.position LIKE 'c%') AS spaces_before
  FROM workspaces w WHERE w.slug = :'slug';

DO $$ BEGIN
  IF NOT EXISTS (SELECT 1 FROM seed WHERE first_member IS NOT NULL) THEN
    RAISE 'seed: there is no such workspace, or nobody is in it';
  END IF;
END $$;

-- ── People ──────────────────────────────────────────────────────────────────────────────────────────

CREATE TEMP TABLE seed_members ON COMMIT DROP AS
SELECT n, uuidv7() AS id FROM generate_series(0, :members - 1) AS n;

INSERT INTO users (id, email, display_name)
SELECT m.id, m.id || '@seed.invalid',
       (ARRAY['Ada','Bruno','Chloé','Dilan','Elif','Finn','Greta','Hugo','Ines','Jonas'])[m.n % 10 + 1]
         || ' ' || (ARRAY['Albrecht','Moreau','Nowak','Öztürk','Smith','Torres','Weiß'])[m.n % 7 + 1]
  FROM seed_members m;

INSERT INTO memberships (workspace_id, user_id, role)
SELECT seed.workspace_id, m.id, 'member' FROM seed, seed_members m;

-- ── Spaces ──────────────────────────────────────────────────────────────────────────────────────────

CREATE TEMP TABLE seed_spaces ON COMMIT DROP AS
SELECT n, uuidv7() AS id, uuidv7() AS list_id FROM generate_series(0, 4) AS n;

INSERT INTO spaces (workspace_id, id, kind, name, position)
SELECT seed.workspace_id, s.id, 'team',
       (ARRAY['Engineering','Household','Garden','Travel','Recipes'])[s.n + 1],
       'c' || lpad((seed.spaces_before + s.n)::text, 3, '0')
  FROM seed, seed_spaces s;

INSERT INTO access_lists (workspace_id, id, space_id)
SELECT seed.workspace_id, s.list_id, s.id FROM seed, seed_spaces s;

INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
SELECT seed.workspace_id, s.list_id, NULL, 30 FROM seed, seed_spaces s
UNION ALL
SELECT seed.workspace_id, s.list_id, seed.first_member, 40 FROM seed, seed_spaces s;

-- ── Pages ───────────────────────────────────────────────────────────────────────────────────────────

-- Page `n` is number `n / 5` of its space. The first ten of a space are at its top, and the rest are below
-- the page whose number is a tenth of theirs. `own_list`: spread evenly over all of them.
CREATE TEMP TABLE seed_pages ON COMMIT DROP AS
SELECT n, uuidv7() AS id, n % 5 AS space, n / 5 AS k,
       CASE WHEN n / 5 >= 10 THEN ((n / 5 - 10) / 10) * 5 + n % 5 END AS parent,
       CASE WHEN step.size > 0 AND n % step.size = step.size - 1 AND n / step.size < :restricted
            THEN n / step.size END AS restricted
  FROM generate_series(0, :pages - 1) AS n,
       (SELECT CASE WHEN :restricted > 0 THEN greatest(1, :pages / :restricted) ELSE 0 END AS size) AS step;
ALTER TABLE seed_pages ADD COLUMN own_list UUID;
UPDATE seed_pages SET own_list = uuidv7() WHERE restricted IS NOT NULL;
CREATE UNIQUE INDEX ON seed_pages (n);
CREATE INDEX ON seed_pages (parent);
ANALYZE seed_pages;

-- Each page with the nearest list on its way up, which Postgres checks at the end.
WITH RECURSIVE listed AS (
  SELECT p.n, coalesce(p.own_list, s.list_id) AS list_id
    FROM seed_pages p JOIN seed_spaces s ON s.n = p.space WHERE p.parent IS NULL
  UNION ALL
  SELECT c.n, coalesce(c.own_list, listed.list_id) FROM listed JOIN seed_pages c ON c.parent = listed.n
)
INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title, icon, created_by,
                   created_at, updated_at)
SELECT seed.workspace_id, p.id, s.id, up.id, 'a' || p.k % 10, listed.list_id,
       concat_ws(' ',
         (ARRAY['Meeting','Budget','Insurance','Apple pie','Übersicht','Release','Bike','Tax','School','Kitchen',
                'Crème brûlée','Backup','Holiday','Reading','Garden','Project'])[p.n * 7 % 16 + 1],
         (ARRAY['notes','plan','ideas','checklist','2025','2026','draft','history','questions','for Ana','costs',
                'archive','Straße'])[p.n * 5 % 13 + 1],
         CASE WHEN p.n % 3 = 0 THEN p.n END),
       CASE WHEN p.n % 9 = 0 THEN '🌱' END, seed.first_member,
       now() - interval '1 minute' * (:pages - p.n), now() - interval '1 minute' * (p.n * 31 % :pages)
  FROM listed
  JOIN seed_pages p ON p.n = listed.n
  JOIN seed_spaces s ON s.n = p.space
  LEFT JOIN seed_pages up ON up.n = p.parent
 CROSS JOIN seed;

INSERT INTO access_lists (workspace_id, id, space_id, page_id)
SELECT seed.workspace_id, p.own_list, s.id, p.id
  FROM seed, seed_pages p JOIN seed_spaces s ON s.n = p.space WHERE p.own_list IS NOT NULL;

-- Each has one of the new members, and every other one the first member too.
INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
SELECT seed.workspace_id, p.own_list, seed.first_member, 40 FROM seed, seed_pages p
 WHERE p.own_list IS NOT NULL AND (p.restricted % 2 = 0 OR :members = 0)
UNION ALL
SELECT seed.workspace_id, p.own_list, m.id, 40
  FROM seed, seed_pages p JOIN seed_members m ON m.n = p.restricted % :members
 WHERE p.own_list IS NOT NULL;

-- ── What the first member keeps ─────────────────────────────────────────────────────────────────────

INSERT INTO page_visits (workspace_id, user_id, page_id, visited_at, score)
SELECT seed.workspace_id, seed.first_member, p.id, now() - interval '3 hours' * p.n, 1 + 40.0 / (p.n + 1)
  FROM seed, seed_pages p WHERE p.n < 200;

INSERT INTO page_favorites (workspace_id, user_id, page_id, position)
SELECT seed.workspace_id, seed.first_member, p.id, 'a' || p.n
  FROM seed, seed_pages p
 WHERE p.n < 10 AND NOT EXISTS (
   SELECT 1 FROM page_favorites f WHERE f.workspace_id = seed.workspace_id AND f.user_id = seed.first_member);

COMMIT;

-- Without this the tree takes half a minute to load until autovacuum comes by.
ANALYZE users, memberships, spaces, access_lists, access_grants, pages, page_visits, page_favorites;
