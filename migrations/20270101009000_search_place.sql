-- Search finds a page also by the titles of the pages that it is in ("budget" below "Kitchen" answers
-- "kitchen budget"), so its index has the page above each. The trigger watches that too.
CREATE OR REPLACE TRIGGER pages_new_search_version
    BEFORE UPDATE OF title, other_names, icon, space_id, parent_id, access_list_id, trashed_at, created_by, updated_at ON pages
    FOR EACH ROW
    WHEN ((OLD.title, OLD.other_names, OLD.icon, OLD.space_id, OLD.parent_id, OLD.access_list_id, OLD.trashed_at, OLD.created_by, OLD.updated_at)
          IS DISTINCT FROM
          (NEW.title, NEW.other_names, NEW.icon, NEW.space_id, NEW.parent_id, NEW.access_list_id, NEW.trashed_at, NEW.created_by, NEW.updated_at))
    EXECUTE FUNCTION pages_new_search_version();
