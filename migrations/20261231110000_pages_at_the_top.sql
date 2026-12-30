-- A page that goes to the top of a space gets its position from the first or the last one there, or from those beside it.
-- `pages_sibling_position_key` finds these for pages below another one. At the top it has the pages of all spaces mixed, so
-- without this index Postgres reads a whole space to put one page into it, and all who write in the workspace wait
-- meanwhile. With `workspace_id` at the end, like the other indexes on `pages`.
CREATE INDEX pages_at_the_top ON pages (space_id, position, workspace_id) WHERE parent_id IS NULL;
