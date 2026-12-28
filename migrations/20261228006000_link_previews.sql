-- Which links to other sites the text of a page has, as the server has last read it: the SHA-256 of each address.
ALTER TABLE page_projection ADD COLUMN web_links BYTEA[] NOT NULL DEFAULT '{}';

-- Previews of links: what the server has found behind a link on a page, to show in its place. They belong to the page:
-- whoever reads it sees them, and they go with it. Nothing says that another page has the same link.
--
-- One lives as long as its link is in the text of its page (`page_projection.web_links`). Whatever stores the text
-- removes those whose link has gone. One that was asked for a moment ago is there before the text is stored.
CREATE TABLE link_previews (
    workspace_id UUID NOT NULL,
    id UUID NOT NULL,
    page_id UUID NOT NULL,
    href TEXT NOT NULL,
    href_sha256 BYTEA NOT NULL, -- an address can be too long for an index
    -- What became of the last time that somebody asked. While it is 'waiting' the server has yet to fetch it, also
    -- after a restart.
    state TEXT NOT NULL,
    asked_by UUID, -- in whose name it is fetched
    asked_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    tries SMALLINT NOT NULL DEFAULT 0, -- how many times the server has begun with it
    -- What was found the last time that it worked. The title and the description are text of strangers, one line
    -- each, cleaned and cut by `zettel_api::PreviewTitle` and the like before it is stored. The host is the name or
    -- the number of the server that answered, which this server has from the address and never from the page.
    fetched_at TIMESTAMPTZ,
    host TEXT,
    title TEXT,
    description TEXT,
    picture_id UUID, -- a blob that only previews have
    PRIMARY KEY (workspace_id, id),
    CONSTRAINT link_previews_href_key UNIQUE (page_id, href_sha256, workspace_id),
    CONSTRAINT link_previews_page_fkey FOREIGN KEY (workspace_id, page_id) REFERENCES pages ON DELETE CASCADE,
    CONSTRAINT link_previews_picture_fkey FOREIGN KEY (workspace_id, picture_id) REFERENCES blobs,
    CONSTRAINT link_previews_asked_by_fkey FOREIGN KEY (asked_by) REFERENCES users ON DELETE SET NULL,
    CONSTRAINT link_previews_state_check CHECK (state IN ('waiting', 'ready', 'failed')),
    CONSTRAINT link_previews_sha256_check CHECK (octet_length(href_sha256) = 32),
    CONSTRAINT link_previews_href_check CHECK (href ~* '^https?://' AND char_length(href) <= 2048),
    CONSTRAINT link_previews_text_check CHECK (
        char_length(host) <= 253 AND host ~ '^([a-z0-9._-]+|\[[0-9a-f:]+\])$'
        AND char_length(title) <= 300 AND char_length(description) <= 500),
    CONSTRAINT link_previews_found_check CHECK (
        (fetched_at IS NULL) = (host IS NULL)
        AND (state <> 'ready' OR fetched_at IS NOT NULL)
        AND (fetched_at IS NOT NULL OR num_nonnulls(title, description, picture_id) = 0))
);
CREATE INDEX link_previews_waiting ON link_previews (asked_at) WHERE state = 'waiting';
CREATE INDEX link_previews_picture ON link_previews (picture_id) WHERE picture_id IS NOT NULL;
CREATE INDEX link_previews_asked_by ON link_previews (asked_by);

-- A 'picture' is that of a preview. It is never shared with a file, so nobody can tell that somebody has the same one,
-- and it goes with the last preview that has it.
ALTER TABLE blobs DROP CONSTRAINT blobs_state_check,
    ADD CONSTRAINT blobs_state_check CHECK (state IN ('uploading', 'ready', 'archive', 'picture'));

CREATE FUNCTION link_previews_left_a_picture() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    -- Whoever copies a page adds another preview with the same picture, and holds its row meanwhile. The second
    -- statement sees what they have stored.
    PERFORM 1 FROM blobs WHERE workspace_id = OLD.workspace_id AND id = OLD.picture_id FOR UPDATE;
    DELETE FROM blobs b
     WHERE b.workspace_id = OLD.workspace_id AND b.id = OLD.picture_id
       AND NOT EXISTS (SELECT 1 FROM link_previews p
                        WHERE p.workspace_id = OLD.workspace_id AND p.picture_id = OLD.picture_id);
    RETURN NULL;
END $$;
CREATE TRIGGER link_previews_deleted AFTER DELETE ON link_previews
    FOR EACH ROW WHEN (OLD.picture_id IS NOT NULL) EXECUTE FUNCTION link_previews_left_a_picture();
CREATE TRIGGER link_previews_refreshed AFTER UPDATE OF picture_id ON link_previews
    FOR EACH ROW WHEN (OLD.picture_id IS NOT NULL AND OLD.picture_id IS DISTINCT FROM NEW.picture_id)
    EXECUTE FUNCTION link_previews_left_a_picture();

-- How much the server has fetched, and for whom, for its admins. No address and no name of a site.
CREATE TABLE link_preview_use (
    workspace_id UUID NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users ON DELETE CASCADE,
    day DATE NOT NULL,
    made INTEGER NOT NULL DEFAULT 0,
    failed INTEGER NOT NULL DEFAULT 0,
    not_allowed INTEGER NOT NULL DEFAULT 0, -- of those that failed
    bytes BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (workspace_id, user_id, day)
);
CREATE INDEX link_preview_use_user ON link_preview_use (user_id);
CREATE INDEX link_preview_use_day ON link_preview_use (day);
