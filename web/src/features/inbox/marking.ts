import { useMutation, useMutationState, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Notification, NotificationId, NotificationState, WorkspaceId } from "@/api/types";

import { type Told, toldLists } from "./queries";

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

/** The list with the marks that are on their way: the same list while there are none. */
export const withMarks = (told: Told, marks: readonly Mark[]): Told =>
  marks.length === 0
    ? told
    : {
        ...told,
        pages: told.pages.map((part) => ({
          ...part,
          items: part.items.map((one) => marks.reduce(marked, one)),
        })),
      };

/** The query client keeps what is on its way when its screen has gone, and does not know what it is. */
const pressed = new WeakMap<object, Mark>();

const markOf = (sent: unknown): Mark | null =>
  typeof sent === "object" && sent !== null ? (pressed.get(sent) ?? null) : null;

/**
 * Marks what was told as read, or as unread again. **A mark is shown from the press on, until a list
 * that was asked for after the answer says how it is**: `marks` are those on their way, in the order
 * in which they were pressed, also from this screen before it was left, and lie over whatever list arrives meanwhile. So no older answer takes
 * one back, however many are pressed, and a refusal shows what is true. **What the server has taken is written
 * into the lists that are here**, so that it stands too if they cannot be read again. That a notification is not
 * there any more is no failure of it: its comment or its page has gone meanwhile.
 */
export function useMark(workspace: WorkspaceId) {
  const client = useQueryClient();
  const mutationKey = [...keys.inbox(workspace), "mark"];
  const marks = useMutationState({
    filters: { mutationKey, status: "pending" },
    select: ({ state }) => markOf(state.variables),
  }).filter((mark) => mark !== null);
  const { mutate } = useMutation({
    mutationKey,
    // One after the other, in the order in which they were pressed: the last press is what stays.
    scope: { id: `inbox ${workspace}` },
    mutationFn: (mark: Mark) => send(workspace, mark),
    onSuccess: (_answer, mark) => {
      client.setQueriesData<Told>(
        { queryKey: toldLists(workspace) },
        (told) => told && withMarks(told, [mark]),
      );
    },
    // It is on its way until the lists were read again.
    onSettled: () => client.invalidateQueries({ queryKey: keys.inbox(workspace) }),
    meta: { handles: ["not_found"] },
  });
  const mark = (one: Mark) => {
    pressed.set(one, one);
    mutate(one);
  };
  return { marks, mark };
}
