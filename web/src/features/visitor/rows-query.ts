import { infiniteQueryOptions } from "@tanstack/react-query";

import { today } from "@/api/days";
import { nextPart } from "@/api/list";
import { request } from "@/api/request";
import type { GroupKey, PageId, PublicLinkSecret, ViewId } from "@/api/types";

/** Which rows are meant: of a view of a database, and of one group of it from after a row on. */
export interface WhichRows {
  secret: PublicLinkSecret;
  page_id: PageId;
  view_id: ViewId;
  /** `null`: the rows of the view, or the first of each of its groups. */
  group: GroupKey | null;
  /** The row behind which they begin. `null`: at the first. */
  from: PageId | null;
}

/** Rows of a view, in its order and in parts. */
export const rowsQuery = ({ secret, page_id, view_id, group, from }: WhichRows) =>
  infiniteQueryOptions({
    // Without the secret, like every key of a visitor.
    queryKey: ["visit", "rows", page_id, view_id, group, from] as const,
    queryFn: ({ signal, pageParam }) =>
      request(
        "GET /api/shared/{secret}/pages/{page_id}/rows",
        {
          path: { secret, page_id },
          query: { view_id, group, after: pageParam, today: today() },
        },
        signal,
      ),
    initialPageParam: from,
    getNextPageParam: nextPart,
  });
