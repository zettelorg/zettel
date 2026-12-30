-- What somebody may do with a page, by the rules as they are written for people: up from the page to the
-- top of its space, looking at every grant on the way. Nothing here uses `pages.access_list_id`, nor
-- `inherits_from` but to ask whether a list stands alone. Zero is nothing at all.

CREATE FUNCTION best_grant(list UUID, person UUID, role TEXT) RETURNS INT LANGUAGE plpgsql STABLE AS $$
DECLARE
    best INT := 0;
    g access_grants;
BEGIN
    FOR g IN SELECT * FROM access_grants a WHERE a.access_list_id = list LOOP
        IF g.user_id = person
           OR EXISTS (SELECT 1 FROM group_members m WHERE m.group_id = g.group_id AND m.user_id = person)
           OR (g.user_id IS NULL AND g.group_id IS NULL AND role <> 'guest') THEN
            best := greatest(best, g.level);
        END IF;
    END LOOP;
    RETURN best;
END $$;

CREATE FUNCTION at_most(best INT, role TEXT) RETURNS INT LANGUAGE sql IMMUTABLE AS
    'SELECT CASE WHEN role = ''guest'' THEN least(best, 30) ELSE best END';

CREATE FUNCTION level_on_space(workspace UUID, person UUID, space UUID) RETURNS INT LANGUAGE plpgsql STABLE AS $$
DECLARE
    role TEXT;
    top UUID;
BEGIN
    SELECT m.role INTO role FROM memberships m WHERE m.workspace_id = workspace AND m.user_id = person;
    SELECT l.id INTO top FROM access_lists l WHERE l.workspace_id = workspace AND l.space_id = space AND l.page_id IS NULL;
    IF role IS NULL OR top IS NULL THEN
        RETURN 0;
    END IF;
    RETURN at_most(best_grant(top, person, role), role);
END $$;

CREATE FUNCTION level_on_page(workspace UUID, person UUID, page UUID) RETURNS INT LANGUAGE plpgsql STABLE AS $$
DECLARE
    role TEXT;
    here pages;
    own access_lists;
    best INT := 0;
BEGIN
    SELECT m.role INTO role FROM memberships m WHERE m.workspace_id = workspace AND m.user_id = person;
    SELECT * INTO here FROM pages p WHERE p.id = page AND p.workspace_id = workspace;
    IF role IS NULL OR here.id IS NULL THEN
        RETURN 0;
    END IF;
    LOOP
        SELECT * INTO own FROM access_lists l WHERE l.page_id = here.id;
        IF FOUND THEN
            best := greatest(best, best_grant(own.id, person, role));
            EXIT WHEN own.inherits_from IS NULL;
        END IF;
        IF here.parent_id IS NULL THEN
            best := greatest(best, level_on_space(workspace, person, here.space_id));
            EXIT;
        END IF;
        SELECT * INTO here FROM pages p WHERE p.id = here.parent_id;
    END LOOP;
    RETURN at_most(best, role);
END $$;

-- Whether a public link shows this page to the people of the workspace: one on it, or one on a page above it that
-- shows what is below. Nothing gets past a page that is restricted, and nothing is shown in the trash.
CREATE FUNCTION is_public_page(page UUID) RETURNS BOOLEAN LANGUAGE plpgsql STABLE AS $$
DECLARE
    here pages;
BEGIN
    SELECT * INTO here FROM pages p WHERE p.id = page;
    IF here.trashed_at IS NOT NULL THEN
        RETURN FALSE;
    END IF;
    LOOP
        IF EXISTS (SELECT 1 FROM public_links l WHERE l.page_id = here.id AND (l.ends_at IS NULL OR l.ends_at > now())
                      AND (here.id = page OR l.shows = 'page_and_below')) THEN
            RETURN TRUE;
        END IF;
        IF here.parent_id IS NULL
           OR EXISTS (SELECT 1 FROM access_lists l WHERE l.page_id = here.id AND l.inherits_from IS NULL) THEN
            RETURN FALSE;
        END IF;
        SELECT * INTO here FROM pages p WHERE p.id = here.parent_id;
    END LOOP;
END $$;
