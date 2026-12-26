-- The commit of a change looks for the nearest access list of every page that it touched (see
-- `pages_with_wrong_list`). For tens of thousands of pages, one by one, that was most of the time that moving a
-- large page to another space took. After 500 pages the trigger now looks at the whole workspace, once, and is done.
--
-- At a commit that is enough: its triggers run after the last change, so what they find is what is stored.
-- `SET CONSTRAINTS … IMMEDIATE` makes them run earlier. So that they look again at whatever comes later, every
-- statement that may give a page another list begins the count anew. (`ratchet:sql` refuses it all the same.)
CREATE FUNCTION pages_count_anew() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM set_config('zettel.nearest_list', '', TRUE);
    RETURN NULL;
END $$;
CREATE TRIGGER pages_count_anew BEFORE INSERT OR UPDATE OF parent_id, space_id, access_list_id ON pages
    FOR EACH STATEMENT EXECUTE FUNCTION pages_count_anew();

CREATE OR REPLACE FUNCTION pages_nearest_list() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    enough CONSTANT INT := 500;
    -- The workspace. How many pages in it were looked at follows after it.
    here CONSTANT TEXT := NEW.workspace_id || ' ';
    counted CONSTANT TEXT := coalesce(current_setting('zettel.nearest_list', TRUE), '');
    looked_at INT := 0;
    wrong UUID;
BEGIN
    IF starts_with(counted, here) THEN
        looked_at := substr(counted, length(here) + 1);
    END IF;
    IF looked_at > enough THEN
        RETURN NULL;
    END IF;
    PERFORM set_config('zettel.nearest_list', here || (looked_at + 1), TRUE);
    IF looked_at = enough THEN
        -- All of them, and no `LIMIT`: with one, Postgres plans to find a wrong page at once, and there is none.
        SELECT (array_agg(w.id))[1] INTO wrong FROM pages_with_wrong_list w WHERE w.workspace_id = NEW.workspace_id;
    ELSE
        SELECT w.id INTO wrong FROM pages_with_wrong_list w WHERE w.workspace_id = NEW.workspace_id AND w.id = NEW.id;
        -- A page that is new has only new ones below it, which are looked at themselves.
        IF wrong IS NULL AND TG_OP = 'UPDATE' AND NEW.access_list_id <> OLD.access_list_id THEN
            SELECT w.id INTO wrong FROM pages_with_wrong_list w
             WHERE w.workspace_id = NEW.workspace_id AND w.parent_id = NEW.id LIMIT 1;
        END IF;
    END IF;
    IF wrong IS NOT NULL THEN
        PERFORM refuse_wrong_list(wrong);
    END IF;
    RETURN NULL;
END $$;
