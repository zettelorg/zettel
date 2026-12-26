-- Structural foreign keys are DEFERRABLE INITIALLY DEFERRED: a page and its access list point at
-- each other, and a subtree moves between spaces row by row. They are all checked at COMMIT.
--
-- Index column order matters here. Only a primary key and the (workspace_id, space_id, id) targets
-- of foreign keys start with workspace_id; every other index starts with its selective column.
-- Before the first ANALYZE the planner cannot tell indexes apart, and it would check foreign keys
-- by scanning a whole workspace. Measured on 18.7: 100,000 pages in one transaction take 2 s this
-- way, and had not committed after 3 minutes with workspace_id first.

CREATE TABLE spaces (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id UUID NOT NULL,
    kind TEXT NOT NULL CONSTRAINT spaces_kind_check CHECK (kind IN ('team', 'private')),
    name TEXT NOT NULL,
    icon TEXT,
    owner_id UUID, -- private spaces only; NULL once the owner has left the workspace
    position TEXT COLLATE "C" NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT spaces_name_check CHECK (name = btrim(name) AND char_length(name) BETWEEN 1 AND 100),
    CONSTRAINT spaces_icon_check CHECK (char_length(icon) BETWEEN 1 AND 16),
    CONSTRAINT spaces_position_check CHECK (char_length(position) BETWEEN 2 AND 200),
    CONSTRAINT spaces_owner_check CHECK (kind = 'private' OR owner_id IS NULL),
    CONSTRAINT spaces_owner_fkey FOREIGN KEY (workspace_id, owner_id)
        REFERENCES memberships ON DELETE SET NULL (owner_id)
);
CREATE UNIQUE INDEX spaces_one_private_per_member ON spaces (workspace_id, owner_id) WHERE kind = 'private';
-- Only team spaces are ordered. An index cannot be deferred, so give all of them new positions beyond the last one.
CREATE UNIQUE INDEX spaces_team_position_key ON spaces (workspace_id, position) WHERE kind = 'team';

CREATE TABLE pages (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id UUID NOT NULL,
    space_id UUID NOT NULL,
    parent_id UUID CONSTRAINT pages_not_own_parent CHECK (parent_id <> id),
    position TEXT COLLATE "C" NOT NULL,
    access_list_id UUID NOT NULL, -- the nearest list on the path to the root
    title TEXT NOT NULL DEFAULT '',
    icon TEXT,
    trashed_at TIMESTAMPTZ,
    trash_root_id UUID, -- the page whose trashing took this one along
    trashed_by UUID REFERENCES users ON DELETE SET NULL,
    created_by UUID REFERENCES users ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- When the title or the text was last edited. Moving, ordering, sharing, trashing and icons leave it.
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    search_version UUID NOT NULL DEFAULT gen_random_uuid(), -- see `pages_new_search_version` below
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT pages_space_id_key UNIQUE (workspace_id, space_id, id), -- target of the keys below
    -- Deferrable, so one UPDATE may renumber all siblings: it is checked per statement, not per row.
    CONSTRAINT pages_sibling_position_key UNIQUE NULLS NOT DISTINCT (parent_id, position, space_id, workspace_id)
        DEFERRABLE INITIALLY IMMEDIATE,
    CONSTRAINT pages_position_check CHECK (char_length(position) BETWEEN 2 AND 200),
    CONSTRAINT pages_title_check CHECK (char_length(title) <= 500),
    CONSTRAINT pages_icon_check CHECK (char_length(icon) BETWEEN 1 AND 16),
    CONSTRAINT pages_trash_check CHECK ((trashed_at IS NULL) = (trash_root_id IS NULL)),
    CONSTRAINT pages_space_fkey FOREIGN KEY (workspace_id, space_id)
        REFERENCES spaces DEFERRABLE INITIALLY DEFERRED,
    CONSTRAINT pages_parent_fkey FOREIGN KEY (workspace_id, space_id, parent_id)
        REFERENCES pages (workspace_id, space_id, id) DEFERRABLE INITIALLY DEFERRED,
    CONSTRAINT pages_trash_root_fkey FOREIGN KEY (workspace_id, trash_root_id)
        REFERENCES pages DEFERRABLE INITIALLY DEFERRED
);
-- With workspace_id at the end: before the first ANALYZE the planner else combines them with the primary key, and
-- reads the whole workspace for each page. Giving 100,000 pages another list took 21 s that way.
CREATE INDEX pages_parent ON pages (parent_id, workspace_id);
CREATE INDEX pages_access_list ON pages (access_list_id, workspace_id);
CREATE INDEX pages_trash_root ON pages (trash_root_id) WHERE trash_root_id IS NOT NULL;
CREATE INDEX pages_trashed_by ON pages (trashed_by) WHERE trashed_by IS NOT NULL;
CREATE INDEX pages_created_by ON pages (created_by);

-- What a search index holds of a page is old when its copy of `search_version` differs. The version is
-- compared and nothing else: it has no order. A trigger sets it, because a write that forgot to
-- would leave a page out of search, or in it, without any error. An edited text shows in `updated_at`.
CREATE FUNCTION pages_new_search_version() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.search_version := gen_random_uuid();
    RETURN NEW;
END $$;
CREATE TRIGGER pages_new_search_version
    BEFORE UPDATE OF title, icon, space_id, access_list_id, trashed_at, updated_at ON pages
    FOR EACH ROW
    WHEN ((OLD.title, OLD.icon, OLD.space_id, OLD.access_list_id, OLD.trashed_at, OLD.updated_at)
          IS DISTINCT FROM
          (NEW.title, NEW.icon, NEW.space_id, NEW.access_list_id, NEW.trashed_at, NEW.updated_at))
    EXECUTE FUNCTION pages_new_search_version();

-- page_id NULL: the space's default list. inherits_from set: extends that list. inherits_from
-- NULL on a page's list: restricted, it stands alone.
CREATE TABLE access_lists (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id UUID NOT NULL,
    space_id UUID NOT NULL,
    page_id UUID,
    inherits_from UUID CONSTRAINT access_lists_not_own_parent CHECK (inherits_from <> id),
    last_owner_id UUID REFERENCES users ON DELETE SET NULL, -- who last had full access, once nobody has
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT access_lists_space_id_key UNIQUE (workspace_id, space_id, id),
    CONSTRAINT access_lists_page_key UNIQUE (page_id, workspace_id),
    CONSTRAINT access_lists_default_check CHECK (page_id IS NOT NULL OR inherits_from IS NULL),
    CONSTRAINT access_lists_space_fkey FOREIGN KEY (workspace_id, space_id)
        REFERENCES spaces ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED,
    CONSTRAINT access_lists_page_fkey FOREIGN KEY (workspace_id, space_id, page_id)
        REFERENCES pages (workspace_id, space_id, id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED,
    CONSTRAINT access_lists_inherits_fkey FOREIGN KEY (workspace_id, space_id, inherits_from)
        REFERENCES access_lists (workspace_id, space_id, id) DEFERRABLE INITIALLY DEFERRED
);
CREATE UNIQUE INDEX access_lists_space_default ON access_lists (space_id) WHERE page_id IS NULL;
CREATE INDEX access_lists_inherits ON access_lists (inherits_from);
CREATE INDEX access_lists_last_owner ON access_lists (last_owner_id) WHERE last_owner_id IS NOT NULL;

ALTER TABLE pages ADD CONSTRAINT pages_access_list_fkey FOREIGN KEY (workspace_id, space_id, access_list_id)
    REFERENCES access_lists (workspace_id, space_id, id) DEFERRABLE INITIALLY DEFERRED;

-- Who can read a page depends on `pages.access_list_id` alone, so one that is wrong shows a page to others. The
-- rule: a page has its own list, or else the one of the page above, or at the top of a space the space's
-- default list; and an own list that extends one extends that same one above. This view has the pages that
-- break it, and nothing that breaks it can be committed.
CREATE VIEW pages_with_wrong_list AS
SELECT p.workspace_id, p.id, p.space_id, p.parent_id
  FROM pages p
  LEFT JOIN access_lists own ON own.workspace_id = p.workspace_id AND own.page_id = p.id
  LEFT JOIN pages up ON up.workspace_id = p.workspace_id AND up.id = p.parent_id
  LEFT JOIN access_lists top
    ON top.workspace_id = p.workspace_id AND top.space_id = p.space_id AND top.page_id IS NULL AND p.parent_id IS NULL
 WHERE p.access_list_id IS DISTINCT FROM coalesce(own.id, up.access_list_id, top.id)
    OR (own.inherits_from IS NOT NULL AND own.inherits_from IS DISTINCT FROM coalesce(up.access_list_id, top.id));

CREATE FUNCTION refuse_wrong_list(page UUID) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    RAISE check_violation USING MESSAGE = format('page %s does not have the nearest access list', page),
        TABLE = 'pages', CONSTRAINT = 'pages_nearest_list';
END $$;

-- Both look at what is stored at the commit, and not at the row as it was when the trigger was queued.
CREATE FUNCTION pages_nearest_list() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    wrong UUID;
BEGIN
    SELECT w.id INTO wrong FROM pages_with_wrong_list w WHERE w.workspace_id = NEW.workspace_id AND w.id = NEW.id;
    -- A page that is new has only new ones below it, which are looked at themselves.
    IF wrong IS NULL AND TG_OP = 'UPDATE' AND NEW.access_list_id <> OLD.access_list_id THEN
        SELECT w.id INTO wrong FROM pages_with_wrong_list w
         WHERE w.workspace_id = NEW.workspace_id AND w.parent_id = NEW.id LIMIT 1;
    END IF;
    IF wrong IS NOT NULL THEN
        PERFORM refuse_wrong_list(wrong);
    END IF;
    RETURN NULL;
END $$;

CREATE FUNCTION access_lists_nearest_list() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    list access_lists;
    wrong UUID;
BEGIN
    -- OLD and NEW are NULL where there is no such row.
    FOREACH list IN ARRAY ARRAY[OLD, NEW] LOOP
        CONTINUE WHEN list.id IS NULL;
        IF list.page_id IS NOT NULL THEN
            SELECT w.id INTO wrong FROM pages_with_wrong_list w
             WHERE w.workspace_id = list.workspace_id AND w.id = list.page_id;
        ELSE
            SELECT w.id INTO wrong FROM pages_with_wrong_list w
             WHERE w.workspace_id = list.workspace_id AND w.space_id = list.space_id AND w.parent_id IS NULL LIMIT 1;
        END IF;
        IF wrong IS NOT NULL THEN
            PERFORM refuse_wrong_list(wrong);
        END IF;
    END LOOP;
    RETURN NULL;
END $$;

-- Measured at a commit: 2.3 s for 100,000 pages that get another list, 3.7 s before the first ANALYZE, and 3.4 s for
-- 100,000 new pages with their foreign keys. The server waits 10 s for a commit (COMMIT_LIMIT in write.rs).
CREATE CONSTRAINT TRIGGER pages_nearest_list_new AFTER INSERT ON pages
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION pages_nearest_list();
CREATE CONSTRAINT TRIGGER pages_nearest_list_changed AFTER UPDATE OF parent_id, space_id, access_list_id ON pages
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
    WHEN ((OLD.parent_id, OLD.space_id, OLD.access_list_id) IS DISTINCT FROM (NEW.parent_id, NEW.space_id, NEW.access_list_id))
    EXECUTE FUNCTION pages_nearest_list();
CREATE CONSTRAINT TRIGGER access_lists_nearest_list AFTER INSERT OR DELETE OR UPDATE OF id, space_id, page_id, inherits_from
    ON access_lists DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION access_lists_nearest_list();

-- user_id and group_id both NULL: everyone in the workspace except guests.
CREATE TABLE access_grants (
    workspace_id UUID NOT NULL,
    access_list_id UUID NOT NULL,
    user_id UUID,
    group_id UUID,
    level SMALLINT NOT NULL CONSTRAINT access_grants_level_check CHECK (level IN (10, 20, 30, 40)),
    granted_by UUID REFERENCES users ON DELETE SET NULL,
    granted_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT access_grants_one_grantee CHECK (num_nonnulls(user_id, group_id) <= 1),
    CONSTRAINT access_grants_grantee_key UNIQUE NULLS NOT DISTINCT (access_list_id, user_id, group_id, workspace_id),
    CONSTRAINT access_grants_list_fkey FOREIGN KEY (workspace_id, access_list_id) REFERENCES access_lists ON DELETE CASCADE,
    CONSTRAINT access_grants_member_fkey FOREIGN KEY (workspace_id, user_id) REFERENCES memberships ON DELETE CASCADE,
    CONSTRAINT access_grants_group_fkey FOREIGN KEY (workspace_id, group_id) REFERENCES groups ON DELETE CASCADE
);
CREATE INDEX access_grants_user ON access_grants (user_id) WHERE user_id IS NOT NULL;
CREATE INDEX access_grants_group ON access_grants (group_id) WHERE group_id IS NOT NULL;
CREATE INDEX access_grants_everyone ON access_grants (workspace_id) WHERE user_id IS NULL AND group_id IS NULL;
CREATE INDEX access_grants_granted_by ON access_grants (granted_by);

CREATE TABLE page_favorites (
    workspace_id UUID NOT NULL,
    user_id UUID NOT NULL,
    page_id UUID NOT NULL,
    position TEXT COLLATE "C" NOT NULL CONSTRAINT page_favorites_position_check CHECK (char_length(position) BETWEEN 2 AND 200),
    PRIMARY KEY (workspace_id, user_id, page_id),
    CONSTRAINT page_favorites_member_fkey FOREIGN KEY (workspace_id, user_id) REFERENCES memberships ON DELETE CASCADE,
    CONSTRAINT page_favorites_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE
);
CREATE INDEX page_favorites_page ON page_favorites (page_id);

-- The 1,000 pages that a member visited last.
CREATE TABLE page_visits (
    workspace_id UUID NOT NULL,
    user_id UUID NOT NULL,
    page_id UUID NOT NULL,
    visited_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- How often, where each visit counts half after 30 days. As of `visited_at`.
    score REAL NOT NULL DEFAULT 1 CONSTRAINT page_visits_score_check CHECK (score > 0),
    PRIMARY KEY (workspace_id, user_id, page_id),
    CONSTRAINT page_visits_member_fkey FOREIGN KEY (workspace_id, user_id) REFERENCES memberships ON DELETE CASCADE,
    CONSTRAINT page_visits_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE
);
CREATE INDEX page_visits_page ON page_visits (page_id);

-- A guest invite may carry one page. Deleting the page for good deletes the invite.
ALTER TABLE invites
    ADD COLUMN page_id UUID,
    ADD COLUMN level SMALLINT CONSTRAINT invites_level_check CHECK (level IN (10, 20, 30)),
    ADD CONSTRAINT invites_page_level_check CHECK ((page_id IS NULL) = (level IS NULL)),
    ADD CONSTRAINT invites_page_role_check CHECK (page_id IS NULL OR role = 'guest'),
    ADD CONSTRAINT invites_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE;
CREATE INDEX invites_page ON invites (page_id) WHERE page_id IS NOT NULL;

-- A token for one space sees and changes nothing outside it. It goes with the space: losing the
-- reference instead would make it one for the whole workspace.
ALTER TABLE api_tokens
    ADD COLUMN space_id UUID, -- NULL: the whole workspace
    -- Whoever made it agreed that an AI client writes wherever they may. Without it: reading only, over MCP.
    ADD COLUMN mcp_writes_everywhere BOOLEAN NOT NULL DEFAULT FALSE,
    ADD CONSTRAINT api_tokens_space_scope_check CHECK (space_id IS NULL OR scope IN ('read', 'write')),
    ADD CONSTRAINT api_tokens_mcp_check CHECK (NOT mcp_writes_everywhere OR (space_id IS NULL AND scope <> 'read')),
    ADD CONSTRAINT api_tokens_space_fkey FOREIGN KEY (workspace_id, space_id) REFERENCES spaces ON DELETE CASCADE;
CREATE INDEX api_tokens_space ON api_tokens (space_id) WHERE space_id IS NOT NULL;

-- Workspaces and members that exist already get what the server gives new ones: a "General" team
-- space, and a private space per member who is not a guest. Nothing to do on a fresh install.
WITH new_spaces AS (
    INSERT INTO spaces (workspace_id, id, kind, name, owner_id, position)
    SELECT w.id, uuidv7(), 'team', 'General', NULL, 'a0' FROM workspaces w
    UNION ALL
    SELECT m.workspace_id, uuidv7(), 'private', 'Private', m.user_id, 'a0' FROM memberships m WHERE m.role <> 'guest'
    RETURNING workspace_id, id, owner_id
), new_lists AS (
    INSERT INTO access_lists (workspace_id, id, space_id)
    SELECT workspace_id, uuidv7(), id FROM new_spaces
    RETURNING workspace_id, id, space_id
), listed AS (
    SELECT l.workspace_id, l.id AS access_list_id, s.owner_id
      FROM new_lists l JOIN new_spaces s ON s.workspace_id = l.workspace_id AND s.id = l.space_id
)
INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
SELECT workspace_id, access_list_id, owner_id, 40 FROM listed WHERE owner_id IS NOT NULL
UNION ALL
SELECT workspace_id, access_list_id, NULL, 30 FROM listed WHERE owner_id IS NULL
UNION ALL
SELECT l.workspace_id, l.access_list_id, m.user_id, 40
  FROM listed l JOIN memberships m ON m.workspace_id = l.workspace_id AND m.role = 'owner'
 WHERE l.owner_id IS NULL;
