import type { PageNode } from "./types";

/**
 * Of an answer about one page, what the tree keeps of it. The answer says more, such as the way to
 * the page and its address, which are asked for with the page itself: kept in the tree as well, they
 * would stay as they were, and be saved in this browser for every page. `tsc` fails here when a page
 * of the tree gets a field that is missing.
 */
export const nodeOf = ({
  id,
  title,
  kind,
  parent_page_id,
  space_id,
  in_space_id,
  detached,
  sort_key,
  other_names,
  icon,
  level,
  updated_at,
  edited_by,
  is_public,
}: PageNode): PageNode => ({
  id,
  title,
  kind,
  parent_page_id,
  space_id,
  in_space_id,
  detached,
  sort_key,
  other_names,
  icon,
  level,
  updated_at,
  edited_by,
  is_public,
});
