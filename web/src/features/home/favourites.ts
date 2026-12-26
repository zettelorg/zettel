import { useMutation, useQueryClient, type QueryClient } from "@tanstack/react-query";

import { request } from "@/api/request";
import type { Favorite, PageId, PageOrder, WorkspaceId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { favoritesQuery } from "@/features/tree";

/** The list with `page` where `order` puts it. A move that names nothing known changes nothing. */
export function moved(
  list: readonly Favorite[],
  page: PageId,
  order: PageOrder,
): readonly Favorite[] {
  const own = list.find(({ page_id }) => page_id === page);
  if (own === undefined) return list;
  const others = list.filter((entry) => entry !== own);
  switch (order.to) {
    case "first":
      return [own, ...others];
    case "last":
      return [...others, own];
    case "before":
    case "after": {
      const at = others.findIndex(({ page_id }) => page_id === order.page_id);
      if (at === -1) return list;
      const place = order.to === "before" ? at : at + 1;
      return [...others.slice(0, place), own, ...others.slice(place)];
    }
  }
}

export function without(list: readonly Favorite[], page: PageId): readonly Favorite[] {
  return list.filter(({ page_id }) => page_id !== page);
}

/**
 * How to ask for `page` at the place `to` of the list, counted from 0, or `null` when that is
 * where it is or no place at all.
 */
export function orderAt(list: readonly Favorite[], page: PageId, to: number): PageOrder | null {
  const from = list.findIndex(({ page_id }) => page_id === page);
  if (from === -1 || to === from || to < 0 || to >= list.length) return null;
  if (to === 0) return { to: "first" };
  if (to === list.length - 1) return { to: "last" };
  const others = without(list, page);
  const next = others[to];
  return next === undefined ? null : { to: "before", page_id: next.page_id };
}

type Change =
  | { change: "add"; page: PageId }
  | { change: "remove"; page: PageId }
  | { change: "move"; page: PageId; order: PageOrder };

function send(workspace: WorkspaceId, input: Change): Promise<null> {
  const path = { workspace_id: workspace, page_id: input.page };
  const route = "/api/workspaces/{workspace_id}/pages/{page_id}/favorite";
  switch (input.change) {
    case "add":
      return request(`PUT ${route}`, { path, body: { order: { to: "last" } } });
    case "move":
      return request(`PUT ${route}`, { path, body: { order: input.order } });
    case "remove":
      return request(`DELETE ${route}`, { path });
  }
}

/** What the list shows while the server has not answered. A new favourite waits for its place. */
function shown(list: readonly Favorite[], input: Change): readonly Favorite[] {
  switch (input.change) {
    case "add":
      return list;
    case "move":
      return moved(list, input.page, input.order);
    case "remove":
      return without(list, input.page);
  }
}

const ask = (client: QueryClient, workspace: WorkspaceId) =>
  client.query({ ...favoritesQuery(workspace), staleTime: 0 }).catch(() => undefined);

/**
 * Changes to the person's favourites. A move and a removal show at once, and are undone on
 * screen when the server refuses; the query client says why. Changes are sent one after the
 * other, because each is about the order the one before left.
 */
export function useFavouriteChange() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const { queryKey } = favoritesQuery(id);
  return useMutation({
    mutationFn: (input: Change) => send(id, input),
    scope: { id: `favourites:${id}` },
    onMutate: async (input) => {
      // An answer that is on its way was read before this change.
      await client.cancelQueries({ queryKey });
      const before = client.getQueryData(queryKey);
      if (before !== undefined) client.setQueryData(queryKey, [...shown(before, input)]);
      return before;
    },
    onError: (_error, _input, before) => {
      if (before !== undefined) client.setQueryData(queryKey, before);
    },
    // Whatever happened, the server's order is the one that counts.
    onSettled: () => ask(client, id),
  });
}
