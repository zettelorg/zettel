import { useQuery, useQueryClient } from "@tanstack/react-query";

import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { PageVersion, LastGoodBody, PageId, RecoveredBody } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { refusals, useChange } from "@/features/changes";
import { useWorkspaceEvents } from "@/features/tree";

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";

/** What can be offered for a page whose text cannot be read. */
export type Offered =
  | { is: "loading" }
  /** The newest version that can still be read. */
  | { is: "version"; version: LastGoodBody }
  /** Nothing of the page can be read any more. */
  | { is: "nothing" }
  /** The page is not damaged: somebody has recovered it meanwhile. */
  | { is: "recovered" }
  | { is: "failed"; error: Error; retry: () => void; retrying: boolean };

/** The newest content of a damaged page that can still be read. */
export function useLastGood(page: PageId): Offered {
  const { id } = useWorkspace();
  const client = useQueryClient();
  // Somebody else may recover the page while this is on screen. That is told as a change to the
  // page, and what is offered here is then asked for again: it says that the page can be read.
  useWorkspaceEvents((event) => {
    if (event.type !== "pages_changed" || !event.page_ids.includes(page)) return;
    void client.invalidateQueries({ queryKey: keys.recovery(id, page) });
  });
  const asked = useQuery({
    queryKey: keys.recovery(id, page),
    queryFn: ({ signal }) =>
      request(`GET ${P}/recovery`, { path: { workspace_id: id, page_id: page } }, signal),
    // The view says each answer in its own words: none of them is a failure of the screen.
    meta: { handles: "all" },
  });
  const code = errorCode(asked.error);
  // What was offered before is no longer true once the server says that the page is whole.
  if (asked.data !== undefined && code !== "conflict") {
    return { is: "version", version: asked.data };
  }
  if (asked.error === null) return { is: "loading" };
  if (code === "not_found") return { is: "nothing" };
  if (code === "conflict") return { is: "recovered" };
  const retry = () => void asked.refetch();
  return { is: "failed", error: asked.error, retry, retrying: asked.isRefetching };
}

const recoverRefusals = refusals(
  [
    "conflict",
    "The page is no longer as it was offered here: somebody recovered it, or a newer version can be read now. Look at what is offered now.",
  ],
  ["forbidden", "You may not change this page, so you cannot recover it."],
  ["not_found", "This page is not there any more."],
  ["page_trashed", "The page is in the trash. Restore it first."],
);

/**
 * Puts a damaged page back to a version, or to an empty page with `null`. The server starts the
 * page over then, and everybody who has it open gets the recovered text.
 */
export function useRecover(page: PageId, onDone: () => void) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const change = useChange<PageVersion | null, RecoveredBody>({
    send: (from) =>
      request(`POST ${P}/body/recover`, {
        path: { workspace_id: id, page_id: page },
        body: { from },
      }),
    notDone: () => "The page was not recovered.",
    unknown: () => "We don't know if the page was recovered.",
    known: () => recoverRefusals,
    done: onDone,
    // Whatever came of it, what is offered may be something else now.
    settled: (_answer, error) =>
      error === null ? undefined : client.invalidateQueries({ queryKey: keys.recovery(id, page) }),
  });
  return change;
}
