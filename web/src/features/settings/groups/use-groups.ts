import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Group, Member } from "@/api/types";
import { useWorkspace } from "@/app/session";

import { useChange } from "../shared/change";
import { showAtOnce } from "../shared/optimistic";
import { refusals, refusalsAbout } from "../shared/refusals";
import { settle } from "../shared/settle";
import { useWhileHere } from "../shared/viewer";

export function useGroups() {
  const { id } = useWorkspace();
  return useQuery({
    queryKey: keys.groups(id),
    queryFn: ({ signal }) =>
      request("GET /api/workspaces/{workspace_id}/groups", { path: { workspace_id: id } }, signal),
  });
}

/**
 * What saving a name is refused for, about the name that was sent. The server answers `conflict`
 * for a name that is taken, naming the field, and for a workspace that is full, naming none.
 * "Not found" is about the group only while the viewer is still in the workspace, which
 * `useWhileHere` asks first.
 */
export const nameRefusals = refusalsAbout<string>(
  [
    "conflict",
    (name, field) =>
      field === "name"
        ? `A group called ${name} exists already. Choose another name.`
        : "A workspace has at most 200 groups. Delete one that is no longer needed, then make this one.",
  ],
  ["not_found", () => "This group is gone: someone has deleted it in the meantime."],
);

/** Makes a group, or renames `group` when there is one. */
export function useSaveGroup(group: Group | null) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const whileHere = useWhileHere();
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
    unknown: (name) =>
      group === null
        ? `We don't know if the group ${name} was made.`
        : `We don't know if the group ${group.name} was renamed.`,
    known: (name) => whileHere(nameRefusals.about(name)),
    settled: (_group, error) => settle(client, error, keys.groups(id)),
  });
}

export const deleteRefusals = refusals(["not_found", "This group is gone already."]);

/** Deletes a group. It waits for the server: its members lose access with it. */
export function useDeleteGroup() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const whileHere = useWhileHere();
  return useChange({
    send: (group: Group) =>
      request("DELETE /api/workspaces/{workspace_id}/groups/{group_id}", {
        path: { workspace_id: id, group_id: group.id },
      }),
    notDone: (group) => `The group ${group.name} was not deleted.`,
    known: () => whileHere(deleteRefusals),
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
  const whileHere = useWhileHere();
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
    unknown: ({ person, inGroup }) =>
      `We don't know if ${person.display_name} was ${inGroup ? "added to" : "removed from"} ${group.name}.`,
    known: () => whileHere(membershipRefusals),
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
