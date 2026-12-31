import type {
  DefaultError,
  InfiniteData,
  QueryKey,
  UseInfiniteQueryOptions,
} from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { nextPart } from "@/api/list";
import { request } from "@/api/request";
import type { NotificationId, NotificationList, WorkspaceId } from "@/api/types";

const N = "/api/workspaces/{workspace_id}/notifications";

/** Which notifications are listed. */
export type Which = "all" | "unread";

export type Told = InfiniteData<NotificationList, NotificationId | null>;

/** Below `keys.inbox`, so the lists are asked for again when the server says that the inbox changed. */
export const toldLists = (workspace: WorkspaceId) => [...keys.inbox(workspace), "list"] as const;

export const toldKey = (workspace: WorkspaceId, which: Which) =>
  [...toldLists(workspace), which] as const;

/** The list part by part, the newest first. */
export const toldQuery = (
  workspace_id: WorkspaceId,
  which: Which,
): UseInfiniteQueryOptions<
  NotificationList,
  DefaultError,
  Told,
  QueryKey,
  NotificationId | null
> => ({
  queryKey: toldKey(workspace_id, which),
  queryFn: ({ signal, pageParam }) => {
    const query = { state: which === "unread" ? which : null, after: pageParam };
    return request(`GET ${N}`, { path: { workspace_id }, query }, signal);
  },
  initialPageParam: null,
  getNextPageParam: nextPart,
  // It is said where the list would be, with a way to ask again.
  meta: { handles: "all" },
});
