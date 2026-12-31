import { useInfiniteQuery, useQuery } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { itemsOf, joined, nextPart } from "@/api/list";
import { request } from "@/api/request";
import type { TokenActivityId } from "@/api/types";
import { useWorkspace } from "@/app/session";

const newest: TokenActivityId | null = null;

/**
 * What programs changed, or tried to, with the viewer's own tokens in this workspace, newest
 * first, a part at a time. Nobody else can ask for it, not even an admin: a line would tell them
 * that a private page exists.
 */
export function useTokenActivity() {
  const { id } = useWorkspace();
  return useInfiniteQuery({
    queryKey: keys.tokenActivity(id),
    queryFn: ({ pageParam, signal }) =>
      request(
        "GET /api/workspaces/{workspace_id}/token-activity",
        { path: { workspace_id: id }, query: { after: pageParam } },
        signal,
      ),
    initialPageParam: newest,
    getNextPageParam: nextPart,
    select: joined,
  });
}

/** How much each of the viewer's tokens read on each day, the latest first. */
export function useTokenReads() {
  const { id } = useWorkspace();
  return useQuery({
    queryKey: keys.tokenReads(id),
    queryFn: ({ signal }) =>
      itemsOf(
        request(
          "GET /api/workspaces/{workspace_id}/token-reads",
          { path: { workspace_id: id } },
          signal,
        ),
      ),
  });
}
