import { describe, expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import { testId } from "@/test/ids";

import { readTree } from "./load";
import { TreeStore, type TreeView } from "./store";
import { aChild, aNode, aPart, aSpace, inPage, inSpace, manualSource } from "./testing";

const page = (n: number) => testId("PageId", n);

function aStore(holdSpaces = false) {
  const server = manualSource([aSpace(1)], holdSpaces);
  const hooks = { gone: vi.fn(), saved: vi.fn(), spaces: vi.fn() };
  const retry = vi.fn();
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
async function loadedWith(...nodes: ReturnType<typeof aNode>[]) {
  const made = aStore();
  made.store.reload();
  await made.parts[0]?.answer(aPart(nodes));
  made.views.length = 0;
  return made;
}

describe("reading the tree", () => {
  it("shows nothing until the last part is there, and then all of it", async () => {
    const { store, parts, views } = aStore();
    store.reload();
    expect(store.view().loaded).toBe(false);
    expect(parts[0]?.question).toBeNull();

    await parts[0]?.answer(aPart([aNode(1), aNode(2)], aNode(2)));
    expect(store.view().loaded).toBe(false);
    expect(parts[1]?.question).toBe(page(2));

    await parts[1]?.answer(aPart([aChild(3, 1)]));
    expect(views).toHaveLength(1);
    expect(store.view()).toMatchObject({ loaded: true, complete: true, failed: false });
    expect(store.view().tree.byId.size).toBe(3);
  });

  it("keeps what an event said about a page while the parts were read", async () => {
    const { store, parts, pages, titles } = aStore();
    store.reload();
    await parts[0]?.answer(aPart([aNode(1), aNode(2)], aNode(2)));
    // Page 1 is renamed and page 2 is taken away after their part was read.
    store.changed([page(1)]);
    store.removed([page(2)]);
    await parts[1]?.answer(aPart([aNode(3)]));
    expect(titles()).toEqual(["Page 3"]);

    await pages[0]?.answer([aNode(1, { title: "Renamed" })]);
    expect(titles()).toEqual(["Renamed", "Page 3"]);
  });

  it("keeps an answer about a page that came before the parts were all read", async () => {
    const { store, parts, pages, titles } = aStore();
    store.reload();
    store.changed([page(1)]);
    await pages[0]?.answer([aNode(1, { title: "Renamed" })]);
    await parts[0]?.answer(aPart([aNode(1), aNode(2)]));
    expect(titles()).toEqual(["Renamed", "Page 2"]);
  });

  it("replaces the tree in one step when what the reader can open has changed", async () => {
    const { store, parts, views, titles, hooks } = await loadedWith(
      aNode(1),
      aNode(2),
      aChild(3, 2),
    );
    store.reload();
    expect(titles()).toEqual(["Page 1", "Page 2"]);
    expect(views).toHaveLength(0);

    await parts[1]?.answer(aPart([aNode(1), aNode(4)]));
    expect(views).toHaveLength(1);
    expect(titles()).toEqual(["Page 1", "Page 4"]);
    expect(hooks.gone).toHaveBeenCalledExactlyOnceWith([page(2), page(3)]);
  });

  it("reads the tree once more when it changed again while it was read", async () => {
    const { store, parts, titles } = await loadedWith(aNode(1));
    store.reload();
    store.reload();
    store.reload();
    expect(parts).toHaveLength(2);
    await parts[1]?.answer(aPart([aNode(1), aNode(2)]));
    expect(titles()).toEqual(["Page 1", "Page 2"]);
    expect(parts).toHaveLength(3);
    await parts[2]?.answer(aPart([aNode(2)]));
    expect(titles()).toEqual(["Page 2"]);
    expect(parts).toHaveLength(3);
  });

  it("does not believe an answer that was asked for before the tree was read again", async () => {
    const { store, parts, pages, titles } = await loadedWith(aNode(1));
    store.changed([page(1)]);
    store.reload();
    await parts[1]?.answer(aPart([aNode(1, { title: "Newest" })]));
    await pages[0]?.answer([aNode(1, { title: "Older" })]);
    expect(titles()).toEqual(["Newest"]);
  });

  it("stops at the most pages the browser holds, and says that there are more", async () => {
    const { source, parts } = manualSource();
    const reading = readTree(source, new AbortController().signal, 3);
    await parts[0]?.answer(aPart([aNode(1), aNode(2)], aNode(2)));
    await parts[1]?.answer(aPart([aNode(3), aNode(4)], aNode(4)));
    await expect(reading).resolves.toMatchObject({ complete: false });
    expect(parts).toHaveLength(2);
  });

  it("shows a saved tree until the server has answered, and then the server's", async () => {
    const { store, parts, titles, hooks } = aStore();
    store.seed({ pages: [aNode(1), aNode(2)], complete: true }, undefined);
    expect(store.view().loaded).toBe(false);
    store.seed(undefined, [aSpace(1)]);
    expect(store.view().loaded).toBe(true);
    expect(titles()).toEqual(["Page 1", "Page 2"]);
    store.reload();
    await parts[0]?.answer(aPart([aNode(2)]));
    expect(titles()).toEqual(["Page 2"]);
    expect(hooks.gone).toHaveBeenCalledExactlyOnceWith([page(1)]);
    store.seed({ pages: [aNode(9)], complete: true }, [aSpace(9)]);
    expect(titles()).toEqual(["Page 2"]);
  });
});

describe("the spaces", () => {
  const names = (view: TreeView) => view.spaces.map(({ name }) => name);

  it("are read with the tree, at the same time, and shown in the same step", async () => {
    const { store, parts, spaces, views, hooks } = aStore(true);
    store.reload();
    expect(parts).toHaveLength(1);
    expect(spaces).toHaveLength(1);

    await parts[0]?.answer(aPart([aNode(1)]));
    expect(store.view().loaded).toBe(false);
    expect(views).toHaveLength(0);
    await spaces[0]?.answer([aSpace(1), aSpace(2)]);
    expect(views).toHaveLength(1);
    expect(store.view().loaded).toBe(true);
    expect(names(store.view())).toEqual(["Space 1", "Space 2"]);
    expect(hooks.spaces).toHaveBeenCalledExactlyOnceWith([aSpace(1), aSpace(2)]);
  });

  it("change with the tree in one step when what the reader can open has changed", async () => {
    const { store, parts, spaces, views } = aStore(true);
    store.reload();
    await spaces[0]?.answer([aSpace(1), aSpace(2)]);
    await parts[0]?.answer(aPart([aNode(1), aNode(2, { space_id: aSpace(2).id })]));
    views.length = 0;

    // Space 2 is no longer the reader's to open: its pages and its name go together.
    store.reload();
    await spaces[1]?.answer([aSpace(1)]);
    expect(views).toHaveLength(0);
    expect(names(store.view())).toEqual(["Space 1", "Space 2"]);
    await parts[1]?.answer(aPart([aNode(1)]));
    expect(views).toHaveLength(1);
    expect(names(store.view())).toEqual(["Space 1"]);
    expect(store.view().tree.byId.size).toBe(1);
  });

  it("are asked for alone when only they changed", async () => {
    const { store, parts, spaces } = aStore(true);
    store.reload();
    await spaces[0]?.answer([aSpace(1)]);
    await parts[0]?.answer(aPart([aNode(1)]));

    store.spacesChanged();
    expect(parts).toHaveLength(1);
    await spaces[1]?.answer([aSpace(1, { name: "Renamed" })]);
    expect(names(store.view())).toEqual(["Renamed"]);
  });

  it("are believed from the later question when the earlier answer arrives last", async () => {
    const { store, parts, spaces } = aStore(true);
    store.reload();
    await spaces[0]?.answer([aSpace(1)]);
    await parts[0]?.answer(aPart([]));

    store.spacesChanged();
    store.spacesChanged();
    await spaces[2]?.answer([aSpace(1, { name: "Second" })]);
    await spaces[1]?.answer([aSpace(1, { name: "First" })]);
    expect(names(store.view())).toEqual(["Second"]);

    // Also when the earlier question came with a reading of the whole tree.
    store.reload();
    store.spacesChanged();
    await spaces[4]?.answer([aSpace(1, { name: "Newest" })]);
    await spaces[3]?.answer([aSpace(1, { name: "With the tree" })]);
    await parts[1]?.answer(aPart([aNode(1)]));
    expect(names(store.view())).toEqual(["Newest"]);
    expect(store.view().tree.byId.size).toBe(1);
  });

  it("count as a failed reading of the tree when they cannot be read", async () => {
    const { store, parts, spaces, retry } = aStore(true);
    store.reload();
    await parts[0]?.answer(aPart([aNode(1)]));
    await spaces[0]?.fail(new Error("no network"));
    expect(store.view()).toMatchObject({ loaded: false, failed: true });
    expect(retry).toHaveBeenCalledOnce();
  });
});

describe("events", () => {
  it("asks for the pages that changed and replaces them", async () => {
    const { store, pages, titles, hooks } = await loadedWith(aNode(1), aNode(2));
    store.changed([page(2), page(3)]);
    expect(pages[0]?.question).toEqual([page(2), page(3)]);
    await pages[0]?.answer([aChild(2, 1, { title: "Moved" }), aNode(3)]);
    expect(titles()).toEqual(["Page 1", "Page 3"]);
    expect(titles(1)).toEqual(["Moved"]);
    expect(hooks.gone).not.toHaveBeenCalled();
  });

  it("removes a page that is missing from the answer", async () => {
    const { store, pages, titles, hooks } = await loadedWith(aNode(1), aNode(2));
    store.changed([page(1), page(2)]);
    await pages[0]?.answer([aNode(2)]);
    expect(titles()).toEqual(["Page 2"]);
    expect(hooks.gone).toHaveBeenCalledExactlyOnceWith([page(1)]);
  });

  it("removes pages at once, without asking", async () => {
    const { store, pages, titles, views, hooks } = await loadedWith(aNode(1), aNode(2));
    store.removed([page(1), page(7)]);
    expect(titles()).toEqual(["Page 2"]);
    expect(views).toHaveLength(1);
    expect(pages).toHaveLength(0);
    expect(hooks.gone).toHaveBeenCalledExactlyOnceWith([page(1)]);
  });

  it("removed and then changed: the page is back once the answer has it", async () => {
    const { store, pages, titles } = await loadedWith(aNode(1));
    store.removed([page(1)]);
    store.changed([page(1)]);
    expect(titles()).toEqual([]);
    await pages[0]?.answer([aNode(1, { title: "Back" })]);
    expect(titles()).toEqual(["Back"]);
  });

  it("changed and then removed: the page stays away when the answer still has it", async () => {
    const { store, pages, titles } = await loadedWith(aNode(1));
    store.changed([page(1)]);
    store.removed([page(1)]);
    await pages[0]?.answer([aNode(1, { title: "Read before it was removed" })]);
    expect(titles()).toEqual([]);
  });

  it("believes the answer to the later question when the earlier one arrives last", async () => {
    const { store, pages, titles } = await loadedWith(aNode(1));
    store.changed([page(1)]);
    store.changed([page(1)]);
    await pages[1]?.answer([aNode(1, { title: "Second" })]);
    await pages[0]?.answer([aNode(1, { title: "First" })]);
    expect(titles()).toEqual(["Second"]);
  });
});

describe("a change the person made", () => {
  const rename = { op: "rename", page: page(1), title: "Mine" } as const;

  it("is shown at once, and no longer when the server refuses it", async () => {
    const { store, titles, views } = await loadedWith(aNode(1));
    store.begin(rename);
    expect(titles()).toEqual(["Mine"]);
    store.fail(rename, store.ticket());
    expect(titles()).toEqual(["Page 1"]);
    expect(views).toHaveLength(2);
  });

  it("becomes the tree's state in the step in which it stops being pending", async () => {
    const { store, titles, views, pages } = await loadedWith(aNode(1));
    store.begin(rename);
    const ticket = store.ticket();
    views.length = 0;
    store.settle(rename, ticket, [aNode(1, { title: "Mine" })], []);
    expect(views).toHaveLength(1);
    expect(views[0]?.ops).toEqual([]);
    expect(titles()).toEqual(["Mine"]);
    expect(pages).toHaveLength(0);
  });

  it("is not overwritten by an older answer that arrives after the server's", async () => {
    const { store, titles, pages } = await loadedWith(aNode(1));
    store.changed([page(1)]);
    store.begin(rename);
    const ticket = store.ticket();
    store.settle(rename, ticket, [aNode(1, { title: "Mine" })], []);
    await pages[0]?.answer([aNode(1, { title: "Read before my change" })]);
    expect(titles()).toEqual(["Mine"]);
  });

  it("asks again when something newer was heard, and stays shown until that answer", async () => {
    const { store, titles, pages } = await loadedWith(aNode(1));
    store.begin(rename);
    const ticket = store.ticket();
    // Somebody else's change to the page is announced while the request is on its way.
    store.changed([page(1)]);
    store.settle(rename, ticket, [aNode(1, { title: "Mine" })], []);
    expect(pages).toHaveLength(2);
    expect(store.view().ops).toEqual([rename]);
    expect(titles()).toEqual(["Mine"]);

    await pages[0]?.answer([aNode(1, { title: "Too old" })]);
    expect(titles()).toEqual(["Mine"]);
    await pages[1]?.answer([aNode(1, { title: "Theirs, after mine" })]);
    expect(store.view().ops).toEqual([]);
    expect(titles()).toEqual(["Theirs, after mine"]);
  });

  it("removes what the server took away, such as a page moved to the trash", async () => {
    const { store, titles, hooks } = await loadedWith(aNode(1), aNode(2), aChild(3, 2));
    const trash = { op: "trash", page: page(2) } as const;
    store.begin(trash);
    expect(store.view().pending.get(page(2))).toBe("trash");
    store.settle(trash, store.ticket(), [], [page(2), page(3)]);
    expect(titles()).toEqual(["Page 1"]);
    expect(store.view().pending.size).toBe(0);
    expect(hooks.gone).toHaveBeenCalledExactlyOnceWith([page(2), page(3)]);
  });
});

describe("a request that fails", () => {
  it("is followed by another reading of the tree, later", async () => {
    const { store, parts, retry } = aStore();
    store.reload();
    await parts[0]?.fail(new Error("no network"));
    expect(store.view()).toMatchObject({ loaded: false, failed: true });
    expect(retry).toHaveBeenCalledExactlyOnceWith(store.reload, 1);

    store.reload();
    await parts[1]?.fail(new Error("no network"));
    expect(retry).toHaveBeenLastCalledWith(store.reload, 2);

    store.reload();
    await parts[2]?.answer(aPart([aNode(1)]));
    expect(store.view()).toMatchObject({ loaded: true, failed: false });
    store.reload();
    await parts[3]?.fail(new Error("no network"));
    expect(retry).toHaveBeenLastCalledWith(store.reload, 1);
  });

  it("reads the tree again when a question about pages failed", async () => {
    const { store, pages, retry, titles } = await loadedWith(aNode(1));
    store.changed([page(1)]);
    await pages[0]?.fail(new Error("no network"));
    expect(titles()).toEqual(["Page 1"]);
    expect(retry).toHaveBeenCalledOnce();
  });

  it.each([
    { name: "the session has ended", status: 401, code: "unauthenticated" },
    { name: "the workspace is gone", status: 404, code: "not_found" },
  ] as const)("waits for the socket when $name", async ({ status, code }) => {
    const { store, parts, retry } = aStore();
    store.reload();
    await parts[0]?.fail(new ApiError(status, code, { code, message: code, field: null }));
    expect(retry).not.toHaveBeenCalled();
  });

  it("believes nothing that arrives after it was halted, and asks for nothing", async () => {
    const { store, parts, pages, views, retry } = await loadedWith(aNode(1));
    store.changed([page(1)]);
    store.reload();
    store.halt();
    await pages[0]?.answer([aNode(1, { title: "Late" })]);
    await parts[1]?.answer(aPart([aNode(2)]));
    expect(views).toHaveLength(1);
    expect(store.view().tree.byId.get(page(1))?.title).toBe("Page 1");

    const rename = { op: "rename", page: page(1), title: "Mine" } as const;
    store.begin(rename);
    store.changed([page(1)]);
    store.settle(rename, store.ticket(), [aNode(1, { title: "Mine" })], []);
    expect(store.view().ops).toEqual([]);
    expect(pages).toHaveLength(1);
    expect(retry).not.toHaveBeenCalled();
  });

  it("reads the tree again when it is connected once more", async () => {
    const { store, parts, titles } = await loadedWith(aNode(1));
    store.halt();
    store.reload();
    await parts[1]?.answer(aPart([aNode(2)]));
    expect(titles()).toEqual(["Page 2"]);
  });

  it("reads the tree again when it was halted and connected while a part was on its way", async () => {
    const { store, parts, titles } = await loadedWith(aNode(1));
    store.reload();
    store.halt();
    store.reload();
    await parts[1]?.fail(new DOMException("aborted", "AbortError"));
    await parts[2]?.answer(aPart([aNode(3)]));
    expect(titles()).toEqual(["Page 3"]);
  });
});
