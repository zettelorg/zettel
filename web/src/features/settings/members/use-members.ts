import { queryOptions, useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Member, WorkspaceId, WorkspaceRole } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";

import { leastRole } from "../access";
import { useChange } from "../shared/change";
import { refusalsAbout } from "../shared/refusals";
import { atLeast, roleNames } from "../shared/roles";
import { settle } from "../shared/settle";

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

/**
 * The names of the sign-in providers this server uses, for whoever can remove people: a rule at a
 * provider may put somebody back. Empty without one, and while that is not known.
 */
export function useProviderNames(): readonly string[] {
  const { role } = useWorkspace();
  const methods = useQuery({
    queryKey: keys.signInMethods,
    queryFn: ({ signal }) => request("GET /api/auth/methods", {}, signal),
    enabled: atLeast(role, "admin"),
    // Only a sentence in a dialog depends on it, so its failure is nobody's news.
    meta: { handles: "all" },
  });
  return methods.data?.providers.map(({ name }) => name) ?? [];
}

/** Whom a refusal is about, where, and what the viewer is there now. */
interface About {
  person: string;
  workspace: string;
  viewer: WorkspaceRole;
}

const gone = ({ person }: About) =>
  `${person} is no longer a member: someone has removed them in the meantime.`;

/**
 * Why the viewer may not: because of what they tried, or because they are no longer an admin.
 * The session is asked again after such a refusal, so `viewer` is the role they have now.
 */
const notAllowed = (about: About, ownersOnly: string) =>
  atLeast(about.viewer, "admin")
    ? ownersOnly
    : `Your own role in ${about.workspace} has changed: you are ${roleNames[about.viewer].toLowerCase()} now, and only admins and owners do this.`;

export const roleRefusals = refusalsAbout<About>(
  [
    "last_owner",
    ({ workspace }) => `${workspace} needs at least one owner. Make someone else an owner first.`,
  ],
  [
    "forbidden",
    (about) =>
      notAllowed(about, "Only an owner can make someone an owner, or change an owner's role."),
  ],
  ["not_found", gone],
);

export interface RoleChange {
  /** The member as they were when the change was asked for: their name outlives their row. */
  member: Member;
  role: WorkspaceRole;
}

/**
 * Gives someone another role. The list shows it only once the server has answered: a role that
 * was shown and then taken back would have told someone they may do what they may not. It says,
 * person by person, whose change is on its way and whose was refused.
 */
export function useChangeRole() {
  const workspace = useWorkspace();
  const { id } = workspace;
  const me = useMe();
  const client = useQueryClient();
  return useChange({
    send: ({ member, role }: RoleChange) =>
      request("PATCH /api/workspaces/{workspace_id}/members/{user_id}", {
        path: { workspace_id: id, user_id: member.user_id },
        body: { role },
      }),
    row: ({ member }) => member.user_id,
    notDone: ({ member }) => `${member.display_name}'s role was not changed.`,
    known: ({ member }) =>
      roleRefusals.about({
        person: member.display_name,
        workspace: workspace.name,
        viewer: workspace.role,
      }),
    done: (changed, { member }) => {
      // The answer is the member as they are now, so the list shows it without waiting again.
      client.setQueryData<Member[]>(keys.members(id), (members) =>
        members?.map((one) => (one.user_id === member.user_id ? changed : one)),
      );
    },
    settled: async (changed, error, { member }) => {
      if (member.user_id === me.user_id) {
        // What the viewer may do comes with the session, so their own change is read from there.
        await client.invalidateQueries({ queryKey: keys.session });
        // Someone who made themselves a guest may not ask for the list any more.
        if (changed !== undefined && !atLeast(changed.role, leastRole.members)) return;
      }
      // Whoever falls below admin loses the invites they made.
      await settle(client, error, keys.members(id), keys.invites(id));
    },
  });
}

export const removalRefusals = refusalsAbout<About>(
  [
    "last_owner",
    ({ person, workspace }) =>
      `${person} is the only owner of ${workspace}. Make someone else an owner first.`,
  ],
  [
    "forbidden",
    (about) =>
      notAllowed(about, `You may not remove ${about.person}. Only an owner can remove an owner.`),
  ],
  ["not_found", gone],
);

/** Takes someone out of the workspace. It waits for the server, like every loss of access. */
export function useRemoveMember() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useChange({
    send: (member: Member) =>
      request("DELETE /api/workspaces/{workspace_id}/members/{user_id}", {
        path: { workspace_id: id, user_id: member.user_id },
      }),
    notDone: "said_by_dialog",
    // Their groups, and the invites they made, change with them.
    settled: (_nothing, error) => settle(client, error, keys.workspace(id)),
  });
}
