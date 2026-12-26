import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { OrphanedAccess } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { refusals, settle, useChange } from "@/features/settings";
import { showToast } from "@/ui";

const W = "/api/workspaces/{workspace_id}";

/** How many pages, in words. */
export function pageCount(count: number): string {
  return count === 1 ? "1 page" : `${count} pages`;
}

/** What nobody has full access to any more. Only an admin may ask. */
export function useOrphans() {
  const { id } = useWorkspace();
  return useQuery({
    queryKey: keys.orphans(id),
    queryFn: ({ signal }) => request(`GET ${W}/orphans`, { path: { workspace_id: id } }, signal),
  });
}

export const takeoverRefusals = refusals([
  "not_found",
  "Somebody has full access to these pages again, so there is nothing to take over.",
]);

export interface TakingOver {
  orphan: OrphanedAccess;
  reason: string;
}

/** Gives the admin full access to orphaned pages. The line goes when the server says so. */
export function useTakeover() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useChange({
    send: ({ orphan, reason }: TakingOver) =>
      request(`POST ${W}/orphans/{access_list_id}/takeover`, {
        path: { workspace_id: id, access_list_id: orphan.access_list_id },
        body: { reason },
      }),
    notDone: () => "Nothing was taken over.",
    known: () => takeoverRefusals,
    done: (_nothing, { orphan }) =>
      showToast({
        title: `You now have full access to ${pageCount(orphan.page_count)}`,
        tone: "success",
      }),
    // After a refusal too: the list was out of date, and now shows why.
    settled: (_nothing, error) => settle(client, error, keys.orphans(id)),
  });
}
