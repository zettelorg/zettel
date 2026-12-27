-- Search goes down a tree along one access list: `pages_below` in `crates/db/src/search/reader.rs`. With the list in this
-- index it never reads a child that is on another one, so nobody can tell by the time how many hidden ones there are.
-- It begins with `parent_id` as before, for everything else that looks for the children of a page.
DROP INDEX pages_parent;
CREATE INDEX pages_parent ON pages (parent_id, access_list_id, workspace_id);
