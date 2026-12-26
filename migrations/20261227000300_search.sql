-- "Also known as": other names of a page, which search treats like its title.
--
-- `pages.search_version` and its trigger came with the pages. This only makes the trigger watch the
-- new column too, and the author, whom search filters by.
ALTER TABLE pages ADD COLUMN other_names TEXT[] NOT NULL DEFAULT '{}' CONSTRAINT pages_other_names_check CHECK (
    cardinality(other_names) <= 10 AND array_position(other_names, NULL) IS NULL
    AND char_length(array_to_string(other_names, '')) <= 2000);

CREATE OR REPLACE TRIGGER pages_new_search_version
    BEFORE UPDATE OF title, other_names, icon, space_id, access_list_id, trashed_at, created_by, updated_at ON pages
    FOR EACH ROW
    WHEN ((OLD.title, OLD.other_names, OLD.icon, OLD.space_id, OLD.access_list_id, OLD.trashed_at, OLD.created_by, OLD.updated_at)
          IS DISTINCT FROM
          (NEW.title, NEW.other_names, NEW.icon, NEW.space_id, NEW.access_list_id, NEW.trashed_at, NEW.created_by, NEW.updated_at))
    EXECUTE FUNCTION pages_new_search_version();
