import type { PageId, RecentPage, Timestamp } from "@/api/types";

/** As many recent pages as the server sends. */
export const KEPT = 200;
/** What one visit counts, in the thousandths the server counts in. */
const ONE_VISIT = 1000;

/**
 * The recent pages after the person opened `page` at `at`: the server's list is only asked for
 * when the workspace connects, and what they open here must be at its top at once. The page that
 * is at the top already is the one on screen, and is not counted again.
 */
export function visited(
  list: readonly RecentPage[] | undefined,
  page: PageId,
  at: Timestamp,
): readonly RecentPage[] {
  const before = list ?? [];
  if (before[0]?.page_id === page) return before;
  const known = before.find(({ page_id }) => page_id === page);
  const now: RecentPage = {
    page_id: page,
    visited_at: at,
    score_milli: (known?.score_milli ?? 0) + ONE_VISIT,
  };
  return [now, ...before.filter(({ page_id }) => page_id !== page)].slice(0, KEPT);
}
