import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { NewSpace, Space, SpaceEdit, SpaceId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { refusals, settle, showAtOnce, useChange } from "@/features/settings";
import { spacesQuery } from "@/features/sharing";

const W = "/api/workspaces/{workspace_id}";

export function useSpaces() {
  const { id } = useWorkspace();
  return useQuery(spacesQuery(id));
}

/** Makes a team space. It is in the list once the server has made it. */
export function useCreateSpace() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useChange({
    send: (space: NewSpace) =>
      request(`POST ${W}/spaces`, { path: { workspace_id: id }, body: space }),
    notDone: () => "The space was not made.",
    settled: (_space, error) => settle(client, error, keys.spaces(id)),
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
  const client = useQueryClient();
  return {
    send: ({ space, edit }: SpaceChange) =>
      request(`PATCH ${W}/spaces/{space_id}`, {
        path: { workspace_id: id, space_id: space.id },
        body: edit,
      }),
    notDone: ({ space }: SpaceChange) => `“${space.name}” was not changed.`,
    known: () => editRefusals,
    settled: (_space: Space | undefined, error: Error | null) =>
      settle(client, error, keys.spaces(id)),
  };
}

/** A new name or icon for a space, from its form, which says how it went. */
export function useSpaceEdit() {
  return useChange(useSpaceChange());
}

/**
 * Moves a space by one place. It shows at once, because nobody acts on the order, and is taken
 * back if the server refuses, with a line above the list that says so. Several can be on their way.
 */
export function useSpaceMove() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useChange({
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
  "It still has pages, counting the ones in the trash. Move them or delete them for good, then delete the space.",
]);

/** Deletes a space, from its dialog. The row goes when the server says so, not before. */
export function useDeleteSpace() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useChange({
    send: (space: Space) =>
      request(`DELETE ${W}/spaces/{space_id}`, { path: { workspace_id: id, space_id: space.id } }),
    notDone: "said_by_dialog",
    settled: (_nothing, error) => settle(client, error, keys.spaces(id)),
  });
}
