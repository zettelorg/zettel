import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Group, GroupId, UserId } from "@/api/types";
import { useWorkspace } from "@/app/session";

import { showAtOnce } from "../shared/optimistic";
import { refusals } from "../shared/refusals";

export function useGroups() {
  const { id } = useWorkspace();
  return useQuery({
    queryKey: keys.groups(id),
    queryFn: ({ signal }) =>
      request("GET /api/workspaces/{workspace_id}/groups", { path: { workspace_id: id } }, signal),
  });
}

export function nameRefusals(name: string) {
  return refusals(["conflict", `A group called ${name} exists already. Choose another name.`]);
}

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
    onSuccess: () => client.invalidateQueries({ queryKey: keys.groups(id) }),
    meta: { handles: ["conflict"] },
  });
}

/** Deletes a group. It waits for the server: its members lose access with it. */
export function useDeleteGroup() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: (group: GroupId) =>
      request("DELETE /api/workspaces/{workspace_id}/groups/{group_id}", {
        path: { workspace_id: id, group_id: group },
      }),
    onSuccess: () => client.invalidateQueries({ queryKey: keys.groups(id) }),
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

/**
 * Puts someone into a group or takes them out. The list shows it at once and takes it back if the
 * server refuses. Both requests may be repeated, so a second click does no harm.
 */
export function useGroupMembership(group: GroupId) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const mutationKey = ["group-membership", group];
  const path = { workspace_id: id, group_id: group };
  return useMutation({
    mutationKey,
    mutationFn: ({ user_id, inGroup }: Membership) =>
      inGroup
        ? request("PUT /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}", {
            path: { ...path, user_id },
          })
        : request("DELETE /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}", {
            path: { ...path, user_id },
          }),
    onMutate: (change) =>
      showAtOnce<Group[]>(client, keys.groups(id), (groups) =>
        groups.map((one) => (one.id === group ? withMembership(one, change) : one)),
      ),
    onError: (_error, _change, undo) => undo?.(),
    onSettled: () => {
      // While another change of this group is on its way, the server's list would undo it on
      // the screen. The last one to settle asks.
      if (client.isMutating({ mutationKey }) > 1) return;
      return client.invalidateQueries({ queryKey: keys.groups(id) });
    },
  });
}
