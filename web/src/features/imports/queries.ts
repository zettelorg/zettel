import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";

import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { joined, nextPart } from "@/api/list";
import { request } from "@/api/request";
import type { ImportId, ImportStatus, WorkspaceId } from "@/api/types";

const W = "/api/workspaces/{workspace_id}";

/** How often the server is asked how far an import is, while its screen is open. */
export const POLL_MS = 2000;

/** Whether an import still needs its owner, or the server: it is not over. */
export function isOpen({ is }: ImportStatus): boolean {
  switch (is) {
    case "uploading":
    case "analysing":
    case "ready":
    case "running":
      return true;
    case "done":
    case "failed":
    case "cancelled":
      return false;
  }
}

/** Whether an import goes on by itself, so that asking again shows something new. */
export function movesByItself({ is }: ImportStatus): boolean {
  switch (is) {
    case "uploading":
    case "analysing":
    case "running":
      return true;
    case "ready":
    case "done":
    case "failed":
    case "cancelled":
      return false;
  }
}

/** Nothing comes before the newest import. */
const newest = (): ImportId | null => null;

/** The caller's own imports, and for admins everybody's, newest first, in parts. */
export const importsQuery = (workspace_id: WorkspaceId) =>
  infiniteQueryOptions({
    queryKey: keys.imports(workspace_id),
    queryFn: ({ signal, pageParam }) =>
      request(`GET ${W}/imports`, { path: { workspace_id }, query: { after: pageParam } }, signal),
    initialPageParam: newest(),
    getNextPageParam: nextPart,
    select: joined,
    // The screen says in its own place that its list could not be loaded.
    meta: { handles: "all" },
  });

/** Whether the server has said that an import is not there, or not the caller's to see. */
export const isGone = (error: unknown): boolean => errorCode(error) === "not_found";

/**
 * One import. While it moves by itself, it is asked for again every two seconds, and only while
 * a screen shows it and the window is visible: nothing is asked for on behalf of nobody. So it is
 * after a question that failed, whatever state it was in: the screen says that it asks again, and
 * a server that was away for a moment does not end it. Not once the server has said that the
 * import is gone.
 */
export const importQuery = (workspace_id: WorkspaceId, import_id: ImportId) =>
  queryOptions({
    queryKey: keys.import(workspace_id, import_id),
    queryFn: ({ signal }) =>
      request(`GET ${W}/imports/{import_id}`, { path: { workspace_id, import_id } }, signal),
    refetchInterval: ({ state }) => {
      if (state.error !== null) return isGone(state.error) ? false : POLL_MS;
      return state.data !== undefined && movesByItself(state.data.status) ? POLL_MS : false;
    },
    // A question that failed is said next to the progress, and asked again.
    meta: { handles: "all" },
  });
