import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Group, Member } from "@/api/types";
import { useWorkspace } from "@/app/session";

import { useChange } from "../shared/change";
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

/** What a name is saved for: a group that is there, or one that is to be made. */
interface Naming {
  name: string;
  renaming: boolean;
}

/**
 * What saving a name is refused for. The server answers `conflict` for a name that is taken,
 * naming the field, and for a workspace that is full, naming none. Only a group that is there
 * can be gone: "not found" for a new one is about the workspace, which the server's words say.
 */
export const nameRefusals = refusalsAbout<Naming>(
  [
    "conflict",
    ({ name }, field) =>
      field === "name"
        ? `A group called ${name} exists already. Choose another name.`
        : "A workspace has at most 200 groups. Delete one that is no longer needed, then make this one.",
  ],
  [
    "not_found",
    ({ renaming }) =>
      renaming
        ? "This group is gone: someone has deleted it in the meantime."
        : "This workspace is not there for you any more.",
  ],
);

/** Makes a group, or renames `group` when there is one. */
export function useSaveGroup(group: Group | null) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useChange({
    send: (name: string) =>
      group === null
        ? request("POST /api/workspaces/{workspace_id}/groups", {
            path: { workspace_id: id },
            body: { name },
          })
        : request("PATCH /api/workspaces/{workspace_id}/groups/{group_id}", {
            path: { workspace_id: id, group_id: group.id },
            body: { name },
          }),
    notDone: (name) =>
      group === null
        ? `The group ${name} was not made.`
        : `The group ${group.name} was not renamed.`,
    known: (name) => nameRefusals.about({ name, renaming: group !== null }),
    settled: (_group, error) => settle(client, error, keys.groups(id)),
  });
}

export const deleteRefusals = refusals(["not_found", "This group is gone already."]);

/** Deletes a group. It waits for the server: its members lose access with it. */
export function useDeleteGroup() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useChange({
    send: (group: Group) =>
      request("DELETE /api/workspaces/{workspace_id}/groups/{group_id}", {
        path: { workspace_id: id, group_id: group.id },
      }),
    notDone: "said_by_dialog",
    settled: (_nothing, error) => settle(client, error, keys.groups(id)),
  });
}

export interface Membership {
  /** The person as they were listed when the box was ticked: their name outlives the list. */
  person: Member;
  /** Whether the person is to be in the group afterwards. */
  inGroup: boolean;
}

function withMembership(group: Group, { person, inGroup }: Membership): Group {
  const others = group.member_ids.filter((id) => id !== person.user_id);
  return { ...group, member_ids: inGroup ? [...others, person.user_id] : others };
}

export const membershipRefusals = refusals([
  "not_found",
  "The group or the person is gone: someone has removed one of them in the meantime.",
]);

/**
 * Puts someone into a group or takes them out. The list shows it at once and takes it back if the
 * server refuses. Changes to one group are sent one after another, in the order they were made:
 * ticking and unticking the same person must not arrive the other way round. Whose change was
 * refused is said person by person, and in a toast once the dialog is closed.
 */
export function useGroupMembership(group: Group) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const path = { workspace_id: id, group_id: group.id };
  const groups = keys.groups(id);
  const scope = `group-membership:${group.id}`;
  const within = (change: Membership) => (all: Group[]) =>
    all.map((one) => (one.id === group.id ? withMembership(one, change) : one));
  return useChange({
    scope,
    send: ({ person, inGroup }: Membership) =>
      inGroup
        ? request("PUT /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}", {
            path: { ...path, user_id: person.user_id },
          })
        : request("DELETE /api/workspaces/{workspace_id}/groups/{group_id}/members/{user_id}", {
            path: { ...path, user_id: person.user_id },
          }),
    row: ({ person }) => person.user_id,
    notDone: ({ person, inGroup }) =>
      `${person.display_name} was not ${inGroup ? "added to" : "removed from"} ${group.name}.`,
    known: () => membershipRefusals,
    early: (change) =>
      showAtOnce(client, groups, within(change), within({ ...change, inGroup: !change.inGroup })),
    settled: (_nothing, error) => {
      // While another change of this group is waiting, the server's list would undo it on the
      // screen. The last one to settle asks.
      const last = client.isMutating({ predicate: (one) => one.options.scope?.id === scope }) <= 1;
      return settle(client, error, ...(last ? [groups] : []));
    },
  });
}
