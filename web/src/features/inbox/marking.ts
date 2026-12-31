import { useMutation, useQueryClient, type QueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Notification, NotificationId, NotificationState, WorkspaceId } from "@/api/types";

import { toldKey, type Told } from "./queries";

const N = "/api/workspaces/{workspace_id}/notifications";

/** What the server says of one notification, and of that one and everything before it. */
export type Mark =
  | { mark: "one"; id: NotificationId; state: NotificationState }
  | { mark: "through"; id: NotificationId };

function send(workspace_id: WorkspaceId, mark: Mark): Promise<unknown> {
  if (mark.mark === "through") {
    return request(`PUT ${N}/read`, { path: { workspace_id }, body: { through: mark.id } });
  }
  const path = { workspace_id, notification_id: mark.id };
  return request(`PUT ${N}/{notification_id}/state`, { path, body: { state: mark.state } });
}

/** How a notification is after that. Their ids are in the order in which they were told. */
function marked(told: Notification, mark: Mark): Notification {
  if (mark.mark === "one") return told.id === mark.id ? { ...told, state: mark.state } : told;
  return told.id <= mark.id ? { ...told, state: "read" } : told;
}

/** Shows it at once, in both lists. That of what is unread loses it as soon as it is asked for anew. */
function showMarked(client: QueryClient, workspace: WorkspaceId, mark: Mark): void {
  for (const which of ["all", "unread"] as const) {
    client.setQueryData<Told>(toldKey(workspace, which), (told) =>
      told === undefined
        ? told
        : {
            ...told,
            pages: told.pages.map((part) => ({
              ...part,
              items: part.items.map((one) => marked(one, mark)),
            })),
          },
    );
  }
}

/**
 * Marks what was told as read, or as unread again. It is shown at once, and the lists and the number in the sidebar
 * are asked for again after the answer, so a refusal shows what is true. That a notification is not there any
 * more is no failure of it: its comment or its page has gone meanwhile.
 */
export function useMark(workspace: WorkspaceId) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (mark: Mark) => send(workspace, mark),
    onMutate: (mark) => showMarked(client, workspace, mark),
    onSettled: () => client.invalidateQueries({ queryKey: keys.inbox(workspace) }),
    meta: { handles: ["not_found"] },
  });
}
