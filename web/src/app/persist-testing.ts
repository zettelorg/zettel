import { QueryClient } from "@tanstack/react-query";
import { vi } from "vitest";

import { restored } from "@/api/boundary";
import { keys } from "@/api/keys";
import type { PageNode } from "@/api/types";
import { testId } from "@/test/ids";
import { aNode, aSpace } from "@/test/pages";
import { aPerson, signedIn } from "@/test/people";

import { CacheKeeper } from "./cache-keeper";
import { disk } from "./disk-testing";
import { claimBrowser } from "./erase";

export { disk };

/**
 * What the tests of the saved copy share: the browser's database, as `idb-keyval` keeps it in its
 * default store (`disk-testing.ts`), and pages of the app that read and write it.
 */

export const ana = aPerson();
export const bob = aPerson({ user_id: testId("UserId", 2), display_name: "Bob" });
export const family = testId("WorkspaceId", 1);
export const anasKey = `zettel:${ana.user_id}:family`;
export const anasTree = `${anasKey}:tree`;

/** A database that opens, for the code that asks before it erases. */
function database() {
  const open = () => {
    const request = Object.assign(new EventTarget(), { result: { close: vi.fn() }, error: null });
    queueMicrotask(() => request.dispatchEvent(new Event("success")));
    return request;
  };
  vi.stubGlobal("indexedDB", { open, deleteDatabase: vi.fn() });
}

export const tree = (...pages: PageNode[]) => ({ pages, complete: true });
export const diary = aNode(1, { title: "Ana's diary" });

/** One page of the app: a cache of its own, and what keeps it on disk. */
export function aPage(client = new QueryClient(), slug: string | null = "family") {
  const confirm = vi.fn();
  /** What the server last said of the session: a test turns it. */
  const session = { ended: false };
  const ended = () => session.ended;
  const keeper = new CacheKeeper({ client, slugInAddress: () => slug, confirm, ended });
  return { client, keeper, confirm, session };
}

/** The server answers a question of the page: the answer goes into the cache as one of its own. */
export const answer = (client: QueryClient, key: readonly unknown[], data: unknown) =>
  client.query({ queryKey: key, queryFn: () => data, staleTime: 0, retry: false });

/** Ana's page with her workspace loaded from the server, and saved. */
export async function anasPage(session = signedIn()) {
  await claimBrowser(ana);
  const page = aPage();
  await page.keeper.start();
  await answer(page.client, keys.session, session);
  await answer(page.client, keys.recent(family), []);
  await answer(page.client, keys.favorites(family), []);
  // The sidebar reads the tree and the spaces, and puts both into the cache.
  page.client.setQueryData(keys.spaces(family), [aSpace(1)]);
  page.client.setQueryData(keys.tree(family), tree(diary));
  await page.keeper.flush();
  return page;
}

/** The page that is opened next, in the same browser. */
export async function nextPage(slug: string | null = "family") {
  const page = aPage(new QueryClient(), slug);
  await page.keeper.start();
  await page.keeper.flush();
  return page;
}

export const copyOnDisk = () => restored(disk.store.get(anasKey));
export const savedKeys = () => copyOnDisk()?.clientState.queries.map(({ queryKey }) => queryKey);
export const titlesIn = (client: QueryClient) =>
  client.getQueryData<ReturnType<typeof tree>>(keys.tree(family))?.pages.map(({ title }) => title);
export const everything = (client: QueryClient) =>
  client
    .getQueryCache()
    .getAll()
    .filter(({ state }) => state.data !== undefined);

/** An empty disk, and a database that opens. Call it before each test. */
export function emptyDisk(): void {
  disk.store.clear();
  disk.written.length = 0;
  disk.broken = false;
  disk.busy = null;
  database();
}
