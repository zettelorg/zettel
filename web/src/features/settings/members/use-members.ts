import { queryOptions, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Member, UserId, WorkspaceId, WorkspaceRole } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";

import { refusals } from "../shared/refusals";

/** The members of a workspace, by name. Guests may not ask for it. */
export function membersQuery(workspace: WorkspaceId) {
  return queryOptions({
    queryKey: keys.members(workspace),
    queryFn: ({ signal }) =>
      request(
        "GET /api/workspaces/{workspace_id}/members",
        { path: { workspace_id: workspace } },
        signal,
      ),
  });
}

export function useMembers() {
  return useQuery(membersQuery(useWorkspace().id));
}

export function roleRefusals(workspace: string) {
  return refusals(
    ["last_owner", `${workspace} needs at least one owner. Make someone else an owner first.`],
    ["forbidden", "Only an owner can make someone an owner, or change an owner's role."],
  );
}

export interface RoleChange {
  user_id: UserId;
  role: WorkspaceRole;
}

/**
 * Gives someone another role. The list shows it only once the server has answered: a role that
 * was shown and then taken back would have told someone they may do what they may not.
 */
export function useChangeRole() {
  const { id } = useWorkspace();
  const me = useMe();
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ user_id, role }: RoleChange) =>
      request("PATCH /api/workspaces/{workspace_id}/members/{user_id}", {
        path: { workspace_id: id, user_id },
        body: { role },
      }),
    onSuccess: async (changed, { user_id }) => {
      // The answer is the member as they are now, so the list shows it without waiting again.
      client.setQueryData<Member[]>(keys.members(id), (members) =>
        members?.map((member) => (member.user_id === user_id ? changed : member)),
      );
      // What the viewer may do comes with the session, so their own change is read from there.
      const mine = user_id === me.user_id;
      await Promise.all([
        client.invalidateQueries({ queryKey: keys.members(id) }),
        mine ? client.invalidateQueries({ queryKey: keys.session }) : null,
      ]);
    },
    meta: { handles: ["last_owner", "forbidden"] },
  });
}

export function removalRefusals(person: string, workspace: string) {
  return refusals(
    [
      "last_owner",
      `${person} is the only owner of ${workspace}. Make someone else an owner first.`,
    ],
    ["forbidden", `You may not remove ${person}. Only an owner can remove an owner.`],
  );
}

/** Takes someone out of the workspace. It waits for the server, like every loss of access. */
export function useRemoveMember() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: (user_id: UserId) =>
      request("DELETE /api/workspaces/{workspace_id}/members/{user_id}", {
        path: { workspace_id: id, user_id },
      }),
    // Their groups, and the invites they made, change with them.
    onSuccess: () => client.invalidateQueries({ queryKey: keys.workspace(id) }),
    meta: { handles: ["last_owner", "forbidden"] },
  });
}
