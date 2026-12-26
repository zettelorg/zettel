import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Group, GroupId, UserId } from "@/api/types";
import { useWorkspace } from "@/app/session";

import { useAttempts } from "../shared/attempts";
import { showAtOnce } from "../shared/optimistic";
import { refusals, refusalsAbout } from "../shared/refusals";
import { settle } from "../shared/settle";

export function useGroups() {
  const { id } = useWorkspace();
  return useQuery({
    queryKey: keys.groups(id),
    queryFn: ({ signal }) =>
      request("GET /api/workspaces/{workspace_id}/groups", { path: { workspace_id: id } }, signal),
  });
}

const groupGone = "This group is gone: someone has deleted it in the meantime.";

/**
 * What saving a name is refused for, about the name that was sent. The server answers `conflict`
 * for a name that is taken, naming the field, and for a workspace that is full, naming none.
 */
export const nameRefusals = refusalsAbout<string>(
  [
    "conflict",
    (name, field) =>
      field === "name"
        ? `A group called ${name} exists already. Choose another name.`
        : "A workspace has at most 200 groups. Delete one that is no longer needed, then make this one.",
  ],
  ["not_found", () => groupGone],
);

/** Makes a group, or renames `group` when there is one. */
export function useSaveGroup(group: Group | null) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: (name: string) =>
      group === null
        ? request("POST /api/workspaces/{workspace_id}/groups", {
            path: { workspace_id: id },
            body: { name },
          })
        : request("PATCH /api/workspaces/{workspace_id}/groups/{group_id}", {
            path: { workspace_id: id, group_id: group.id },
            body: { name },
          }),
    onSettled: (_group, error) => settle(client, error, keys.groups(id)),
    meta: { handles: nameRefusals.handles },
  });
}

export const deleteRefusals = refusals(["not_found", "This group is gone already."]);

/** Deletes a group. It waits for the server: its members lose access with it. */
export function useDeleteGroup() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: (group: GroupId) =>
      request("DELETE /api/workspaces/{workspace_id}/groups/{group_id}", {
        path: { workspace_id: id, group_id: group },
      }),
    onSettled: (_nothing, error) => settle(client, error, keys.groups(id)),
    meta: { handles: deleteRefusals.handles },
  });
}

export interface Membership {
  user_id: UserId;
  /** Whether the person is to be in the group afterwards. */
  inGroup: boolean;
}

function withMembership(group: Group, { user_id, inGroup }: Membership): Group {
  const others = group.member_ids.filter((id) => id !== user_id);
  return { ...group, member_ids: inGroup ? [...others, user_id] : others };
}

export const membershipRefusals = refusals([
  "not_found",
  "The group or the person is gone: someone has removed one of them in the meantime.",
]);

/**
 * Puts someone into a group or takes them out. The list shows it at once and takes it back if the
 * server refuses. Changes to one group are sent one after another, in the order they were made:
 * ticking and unticking the same person must not arrive the other way round. `attempts` says,
 * person by person, whose change was refused: several can be on their way at once.
 */
export function useGroupMembership(group: GroupId) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const mutationKey = ["group-membership", group];
  const path = { workspace_id: id, group_id: group };
  const groups = keys.groups(id);
  const within = (change: Membership) => (all: Group[]) =>
    all.map((one) => (one.id === group ? withMembership(one, change) : one));
  const { attempts, began, succeeded, failed } = useAttempts<UserId>();
  const mutation = useMutation({
    mutationKey,
    scope: { id: mutationKey.join(":") },
    mutationFn: ({ user_id, inGroup }: Membership) =>
      inGroup
        ? request("PUT /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}", {
            path: { ...path, user_id },
          })
        : request("DELETE /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}", {
            path: { ...path, user_id },
          }),
    onMutate: (change) => {
      began(change.user_id);
      const back = within({ ...change, inGroup: !change.inGroup });
      return showAtOnce(client, groups, within(change), back);
    },
    onSuccess: (_nothing, { user_id }) => succeeded(user_id),
    onError: (error, { user_id }, takeBack) => {
      takeBack?.();
      failed(user_id, error);
    },
    onSettled: (_nothing, error) => {
      // While another change of this group is waiting, the server's list would undo it on the
      // screen. The last one to settle asks.
      const last = client.isMutating({ mutationKey }) <= 1;
      return settle(client, error, ...(last ? [groups] : []));
    },
    meta: { handles: membershipRefusals.handles },
  });
  return { ...mutation, attempts };
}
