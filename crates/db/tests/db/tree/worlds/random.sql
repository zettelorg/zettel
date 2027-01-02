-- Random workspaces, straight into the tables. Call `setseed` first, and they are the same every time.

-- 0 to n - 1.
CREATE FUNCTION below(n INT) RETURNS INT LANGUAGE sql VOLATILE AS 'SELECT floor(random() * n)::int';

CREATE FUNCTION some_grants(workspace UUID, list UUID, members UUID[], teams UUID[]) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    kind INT;
BEGIN
    FOR i IN 1..below(4) LOOP
        kind := below(6);
        INSERT INTO access_grants (workspace_id, access_list_id, user_id, group_id, level)
        VALUES (workspace, list,
                CASE WHEN kind < 3 THEN members[1 + below(cardinality(members))] END,
                CASE WHEN kind IN (3, 4) THEN teams[1 + below(cardinality(teams))] END,
                10 * (1 + below(4)))
        ON CONFLICT DO NOTHING;
    END LOOP;
END $$;

-- A workspace with most of these people in it, in some role. Returns its id.
CREATE FUNCTION some_workspace(people UUID[]) RETURNS UUID LANGUAGE plpgsql AS $$
DECLARE
    workspace CONSTANT UUID := uuidv7();
    person UUID;
    members UUID[] := '{}';
    teams UUID[] := '{}';
    spaces UUID[] := '{}';
    pages UUID[] := '{}';
    page UUID;
    parent UUID;
    space UUID;
    team UUID;
    list UUID;
    own UUID;
    kind INT;
    is_deep CONSTANT BOOLEAN := below(2) = 0;
BEGIN
    INSERT INTO workspaces (id, name, slug) VALUES (workspace, 'Random', 'w-' || replace(workspace::text, '-', ''));
    FOREACH person IN ARRAY people LOOP
        CONTINUE WHEN below(4) = 0 AND cardinality(members) > 0;
        INSERT INTO memberships (workspace_id, user_id, role)
        VALUES (workspace, person, CASE WHEN cardinality(members) = 0 THEN 'owner'
            ELSE (ARRAY['owner', 'admin', 'member', 'member', 'guest', 'guest'])[1 + below(6)] END);
        members := members || person;
    END LOOP;
    FOR i IN 1..3 LOOP
        team := uuidv7();
        teams := teams || team;
        INSERT INTO groups (workspace_id, id, name) VALUES (workspace, team, 'Team ' || i);
        FOREACH person IN ARRAY members LOOP
            CONTINUE WHEN below(3) > 0;
            INSERT INTO group_members (workspace_id, group_id, user_id) VALUES (workspace, team, person);
        END LOOP;
    END LOOP;
    FOR i IN 1..1 + below(4) LOOP
        space := uuidv7();
        list := uuidv7();
        spaces := spaces || space;
        INSERT INTO spaces (workspace_id, id, kind, name, position) VALUES (workspace, space, 'team', 'Space', 'a' || i);
        INSERT INTO access_lists (workspace_id, id, space_id) VALUES (workspace, list, space);
        PERFORM some_grants(workspace, list, members, teams);
    END LOOP;
    FOREACH person IN ARRAY members LOOP
        CONTINUE WHEN below(2) = 0;
        space := uuidv7();
        list := uuidv7();
        spaces := spaces || space;
        INSERT INTO spaces (workspace_id, id, kind, name, owner_id, position)
        VALUES (workspace, space, 'private', 'Private', person, 'a0');
        INSERT INTO access_lists (workspace_id, id, space_id) VALUES (workspace, list, space);
        INSERT INTO access_grants (workspace_id, access_list_id, user_id, level) VALUES (workspace, list, person, 40);
    END LOOP;
    FOR i IN 1..5 + below(30) LOOP
        page := uuidv7();
        parent := NULL;
        IF i > 1 AND below(5) > 0 THEN
            parent := pages[CASE WHEN is_deep THEN greatest(1, i - 1 - below(3)) ELSE 1 + below(i - 1) END];
            SELECT p.access_list_id, p.space_id INTO list, space FROM pages p WHERE p.id = parent;
        ELSE
            space := spaces[1 + below(cardinality(spaces))];
            SELECT l.id INTO list FROM access_lists l WHERE l.space_id = space AND l.page_id IS NULL;
        END IF;
        -- 0 and 1: no list of its own. 2 and 3: one that adds to the one above. 4: one that stands alone.
        kind := below(5);
        own := NULL;
        IF kind >= 2 THEN
            own := uuidv7();
            INSERT INTO access_lists (workspace_id, id, space_id, page_id, inherits_from)
            VALUES (workspace, own, space, page, CASE WHEN kind < 4 THEN list END);
            PERFORM some_grants(workspace, own, members, teams);
        END IF;
        INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title)
        VALUES (workspace, page, space, parent, 'b' || lpad(i::text, 2, '0'), coalesce(own, list), 'Page ' || i);
        pages := pages || page;
    END LOOP;
    -- Subtrees go to the trash one after the other, so a part of the second may be there already.
    FOR i IN 1..below(3) LOOP
        page := pages[1 + below(cardinality(pages))];
        WITH RECURSIVE sub AS (
            SELECT p.id FROM pages p WHERE p.id = page AND p.trashed_at IS NULL
            UNION ALL
            SELECT c.id FROM sub s JOIN pages c ON c.parent_id = s.id AND c.trashed_at IS NULL
        )
        UPDATE pages p SET trashed_at = now() - make_interval(hours => i), trash_root_id = page
          FROM sub WHERE p.id = sub.id;
    END LOOP;
    RETURN workspace;
END $$;

-- A few public links, of which some have ended. A page may get several, and one in the trash may get one.
CREATE FUNCTION some_links(workspace UUID) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    pages CONSTANT UUID[] := (SELECT array_agg(p.id ORDER BY p.id) FROM pages p WHERE p.workspace_id = workspace);
    keeper CONSTANT UUID := (SELECT m.user_id FROM memberships m WHERE m.workspace_id = workspace AND m.role = 'owner' LIMIT 1);
BEGIN
    FOR i IN 1..below(6) LOOP
        INSERT INTO public_links (workspace_id, id, page_id, secret_sha256, shows, kept_by, ends_at)
        VALUES (workspace, uuidv7(), pages[1 + below(cardinality(pages))], sha256(gen_random_uuid()::text::bytea),
                CASE below(4) WHEN 0 THEN 'page' WHEN 1 THEN 'page_below_and_values' ELSE 'page_and_below' END, keeper,
                CASE below(4) WHEN 0 THEN now() - interval '1 hour' WHEN 1 THEN now() + interval '1 day' END);
    END LOOP;
END $$;

-- Some leave the workspace, and some get another role. What they were granted stays.
CREATE FUNCTION some_leave(workspace UUID) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    person UUID;
BEGIN
    FOR person IN SELECT m.user_id FROM memberships m WHERE m.workspace_id = workspace ORDER BY m.user_id LOOP
        CASE below(8)
            WHEN 0 THEN
                DELETE FROM memberships m WHERE m.workspace_id = workspace AND m.user_id = person;
            WHEN 1 THEN
                UPDATE memberships m SET role = (ARRAY['admin', 'member', 'guest'])[1 + below(3)]
                 WHERE m.workspace_id = workspace AND m.user_id = person;
            ELSE NULL;
        END CASE;
    END LOOP;
END $$;
