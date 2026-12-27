import { useQueryClient, type QueryClient } from "@tanstack/react-query";

import { request } from "@/api/request";
import type { Favorite, PageId, PageNode, PageOrder, WorkspaceId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { showAtOnce, useChange } from "@/features/changes";
import { called, favoritesQuery, sentenceStart } from "@/features/tree";
import { showToast } from "@/ui";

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

/**
 * The list with `entry` back at the place `at`, or without the page when it was no favourite:
 * what a refused change leaves, whatever else has happened to the list meanwhile.
 */
export function putBack(
  list: readonly Favorite[],
  page: PageId,
  entry: Favorite | undefined,
  at: number,
): readonly Favorite[] {
  if (entry === undefined) return list;
  const others = without(list, page);
  const place = Math.min(Math.max(at, 0), others.length);
  return [...others.slice(0, place), entry, ...others.slice(place)];
}

/** A page as a change names it: by its id for the server, by its title for the person. */
type Named = Pick<PageNode, "id" | "title">;

export type FavouriteChange =
  | { change: "add"; page: Named }
  | { change: "remove"; page: Named }
  | { change: "move"; page: Named; order: PageOrder };

function send(workspace: WorkspaceId, input: FavouriteChange): Promise<null> {
  const path = { workspace_id: workspace, page_id: input.page.id };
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
function shown(list: readonly Favorite[], input: FavouriteChange): readonly Favorite[] {
  switch (input.change) {
    case "add":
      return list;
    case "move":
      return moved(list, input.page.id, input.order);
    case "remove":
      return without(list, input.page.id);
  }
}

/** What each change does with a page, as it reads after "was" or "was not". */
const did = {
  add: "added to",
  remove: "removed from",
  move: "moved among",
} as const satisfies Record<FavouriteChange["change"], string>;

/** What is said when it is done. A move shows by itself. */
const done = {
  add: "Added to your favourites",
  remove: "Removed from your favourites",
  move: null,
} as const satisfies Record<FavouriteChange["change"], string | null>;

const ask = (client: QueryClient, workspace: WorkspaceId) =>
  client.query({ ...favoritesQuery(workspace), staleTime: 0 }).catch(() => undefined);

/**
 * The one way to change the person's favourites: `change.mutate({ change: "add", page })`. A move
 * and a removal show at once and are taken back when the server refuses; `failures` says which
 * change failed, by the page's name. Changes are sent one after the other, because each is about
 * the order the one before left, and the server's list is asked for after each.
 */
export function useFavouriteChange() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const { queryKey } = favoritesQuery(id);
  return useChange({
    send: (input: FavouriteChange) => send(id, input),
    scope: `favourites:${id}`,
    row: ({ page }) => page.id,
    notDone: ({ change, page }) =>
      `${sentenceStart(called(page))} was not ${did[change]} your favourites.`,
    unknown: ({ change, page }) =>
      `We don't know if ${called(page)} was ${did[change]} your favourites.`,
    early: (input) => {
      const before = client.getQueryData(queryKey) ?? [];
      const at = before.findIndex(({ page_id }) => page_id === input.page.id);
      return showAtOnce<Favorite[]>(
        client,
        queryKey,
        (now) => [...shown(now, input)],
        (now) => [...putBack(now, input.page.id, before[at], at)],
      );
    },
    done: (_nothing, { change }) => {
      const said = done[change];
      if (said !== null) showToast({ title: said });
    },
    // Whatever happened, the server's order is the one that counts.
    settled: () => ask(client, id),
  });
}
