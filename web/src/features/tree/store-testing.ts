import { vi } from "vitest";

import { TreeStore, type Retry, type TreeView } from "./store";
import { aPart, aSpace, inPage, inSpace, manualSource, type aNode } from "./testing";

/**
 * A store on a server whose answers the test gives by hand. `views` holds what its listeners saw,
 * one entry for each step. With `holdSpaces` the questions about the spaces wait for the test too.
 */
export function aStore(holdSpaces = false) {
  const server = manualSource([aSpace(1)], holdSpaces);
  const hooks = { gone: vi.fn(), saved: vi.fn(), spaces: vi.fn(), appeared: vi.fn() };
  const retry = vi.fn<Retry>();
  const store = new TreeStore(server.source, hooks, retry);
  const views: TreeView[] = [];
  store.subscribe(() => views.push(store.view()));
  const titles = (n = 0) =>
    store
      .view()
      .tree.childrenOf(n === 0 ? inSpace(1) : inPage(n))
      .map(({ title }) => title);
  return { ...server, store, hooks, retry, views, titles };
}

/** A store that has read a tree of these pages. */
export async function loadedWith(...nodes: ReturnType<typeof aNode>[]) {
  const made = aStore();
  made.store.reload();
  await made.parts[0]?.answer(aPart(nodes));
  made.views.length = 0;
  return made;
}
