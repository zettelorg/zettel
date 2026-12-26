import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { NewSpace, Space, SpaceEdit, SpaceId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { refusals, showAtOnce } from "@/features/settings";
import { useSureChange } from "@/features/sharing";
import { spacesQuery } from "@/features/tree";

const W = "/api/workspaces/{workspace_id}";

export function useSpaces() {
  const { id } = useWorkspace();
  return useQuery(spacesQuery(id));
}

/** Makes a team space. It is in the list once the server has made it. */
export function useCreateSpace() {
  const { id } = useWorkspace();
  return useSureChange({
    send: (space: NewSpace) =>
      request(`POST ${W}/spaces`, { path: { workspace_id: id }, body: space }),
    lists: [keys.spaces(id)],
    notDone: () => "The space was not made.",
  });
}

/** The two spaces with their places exchanged. Doing it twice puts both back. */
function exchanged(spaces: Space[], one: SpaceId, other: SpaceId): Space[] {
  const from = spaces.findIndex(({ id }) => id === one);
  const to = spaces.findIndex(({ id }) => id === other);
  const [moved, passed] = [spaces[from], spaces[to]];
  if (moved === undefined || passed === undefined) return spaces;
  return spaces.map((space, index) => (index === from ? passed : index === to ? moved : space));
}

/** The space a move goes next to, when it names one. */
function neighbourOf(edit: SpaceEdit): SpaceId | null {
  if (edit.edit !== "reorder") return null;
  const { order } = edit;
  return order.to === "before" || order.to === "after" ? order.space_id : null;
}

export interface SpaceChange {
  space: Space;
  edit: SpaceEdit;
}

export const editRefusals = refusals([
  "conflict",
  "A private space keeps its name, so that everybody knows whose it is.",
]);

/** What changing a space shares, whether a form asked for it or a row did it at once. */
function useSpaceChange() {
  const { id } = useWorkspace();
  return {
    send: ({ space, edit }: SpaceChange) =>
      request(`PATCH ${W}/spaces/{space_id}`, {
        path: { workspace_id: id, space_id: space.id },
        body: edit,
      }),
    lists: [keys.spaces(id)],
    notDone: ({ space }: SpaceChange) => `“${space.name}” was not changed.`,
    known: () => editRefusals,
  };
}

/** A new name or icon for a space, from its form, which says how it went. */
export function useSpaceEdit() {
  return useSureChange(useSpaceChange());
}

/**
 * Moves a space by one place. It shows at once, because nobody acts on the order, and is taken
 * back if the server refuses, with a line above the list that says so. Several can be on their way.
 */
export function useSpaceMove() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useSureChange({
    ...useSpaceChange(),
    row: ({ space }) => space.id,
    early: ({ space, edit }) => {
      const neighbour = neighbourOf(edit);
      const swap = (now: Space[]) =>
        neighbour === null ? now : exchanged(now, space.id, neighbour);
      return showAtOnce(client, keys.spaces(id), swap, swap);
    },
  });
}

/** Why a space stays although somebody asked to delete it. */
export const deleteRefusals = refusals([
  "conflict",
  "It still has pages, counting the ones in the trash and pages you cannot see. Move them or delete them for good, then delete the space.",
]);

/** Deletes a space, from its dialog. The row goes when the server says so, not before. */
export function useDeleteSpace() {
  const { id } = useWorkspace();
  return useSureChange({
    send: (space: Space) =>
      request(`DELETE ${W}/spaces/{space_id}`, { path: { workspace_id: id, space_id: space.id } }),
    lists: [keys.spaces(id)],
    notDone: (space) => `The space “${space.name}” was not deleted.`,
    known: () => deleteRefusals,
  });
}
