import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { NewSpace, Space, SpaceEdit, SpaceId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { refusals, settle, showAtOnce, shownHere, useAttempts } from "@/features/settings";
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
  return useMutation({
    mutationFn: (space: NewSpace) =>
      request(`POST ${W}/spaces`, { path: { workspace_id: id }, body: space }),
    onSettled: (_space, error) => settle(client, error, keys.spaces(id)),
    meta: shownHere,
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

/**
 * One change to a space: its name, its icon or its place. A move by one place shows at once,
 * because nobody acts on the order, and is taken back if the server refuses. Everything else
 * shows when the server has answered. `attempts` says which rows are busy and which change failed.
 */
export function useSpaceEdit() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const rows = useAttempts<SpaceId>();
  const mutation = useMutation({
    mutationFn: ({ space, edit }: SpaceChange) =>
      request(`PATCH ${W}/spaces/{space_id}`, {
        path: { workspace_id: id, space_id: space.id },
        body: edit,
      }),
    onMutate: ({ space, edit }) => {
      rows.began(space.id);
      const neighbour = neighbourOf(edit);
      if (neighbour === null) return undefined;
      const swap = (now: Space[]) => exchanged(now, space.id, neighbour);
      return showAtOnce(client, keys.spaces(id), swap, swap);
    },
    onSuccess: (_space, { space }) => rows.succeeded(space.id),
    onError: (error, { space }, takeBack) => {
      takeBack?.();
      rows.failed(space.id, error);
    },
    onSettled: (_space, error) => settle(client, error, keys.spaces(id)),
    meta: shownHere,
  });
  return { ...mutation, attempts: rows.attempts };
}

/** `deleteRefusals("Design")`: why the space called so stays. */
export const deleteRefusals = (name: string) =>
  refusals([
    "conflict",
    `“${name}” still has pages, counting the ones in the trash. Move them or delete them for good, then delete the space.`,
  ]);

/** Deletes a space. The row goes when the server says so, not before. */
export function useDeleteSpace() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: (space_id: SpaceId) =>
      request(`DELETE ${W}/spaces/{space_id}`, { path: { workspace_id: id, space_id } }),
    onSettled: (_nothing, error) => settle(client, error, keys.spaces(id)),
    meta: shownHere,
  });
}
