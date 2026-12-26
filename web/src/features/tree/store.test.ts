import { describe, expect, it } from "vitest";

import { ApiError } from "@/api/errors";
import { testId } from "@/test/ids";

import { readTree } from "./load";
import { aStore, loadedWith } from "./store-testing";
import { aChild, aNode, aPart, aSpace, manualSource, settled } from "./testing";

const page = (n: number) => testId("PageId", n);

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

  it("finishes a reading and reads once more when much changed while it was read", async () => {
    const { store, parts, titles } = await loadedWith(aNode(1));
    store.changedMuch();
    store.changedMuch();
    store.changedMuch();
    expect(parts).toHaveLength(2);
    await parts[1]?.answer(aPart([aNode(1), aNode(2)]));
    expect(titles()).toEqual(["Page 1", "Page 2"]);
    expect(parts).toHaveLength(3);
    await parts[2]?.answer(aPart([aNode(2)]));
    expect(titles()).toEqual(["Page 2"]);
    expect(parts).toHaveLength(3);
  });

  it("is not kept from being read by changes that come faster than a reading takes", async () => {
    const { store, parts, titles } = await loadedWith(aNode(1), aNode(2));
    // Access changes again and again, each time before the last reading has its answer.
    for (let round = 1; round <= 5; round += 1) {
      store.changedMuch();
      store.changedMuch();
      await parts[round]?.answer(aPart([aNode(1), aNode(2 + round)]));
      expect(titles()).toEqual(["Page 1", `Page ${2 + round}`]);
    }
  });

  it("takes away at once what an event says is gone, also while the tree is read", async () => {
    const { store, parts, titles } = await loadedWith(aNode(1), aNode(2));
    store.changedMuch();
    store.removed([page(2)]);
    expect(titles()).toEqual(["Page 1"]);
    await parts[1]?.answer(aPart([aNode(1), aNode(2)]));
    expect(titles()).toEqual(["Page 1"]);
  });

  it("never waits for an answer that was asked for before the connection was new", async () => {
    const { store, parts, titles, views } = await loadedWith(aNode(1), aNode(2));
    store.changedMuch();
    // That reading never answers, and the connection is lost and there again.
    store.reload();
    expect(parts).toHaveLength(3);
    await parts[2]?.answer(aPart([aNode(1)]));
    expect(titles()).toEqual(["Page 1"]);

    // And when the old answer comes after all, it is not believed.
    views.length = 0;
    await parts[1]?.answer(aPart([aNode(1), aNode(2)]));
    expect(titles()).toEqual(["Page 1"]);
    expect(views).toHaveLength(0);
    expect(parts).toHaveLength(3);
  });

  it("waits for what is read alongside every change it was told of meanwhile", async () => {
    const { store, parts, titles } = await loadedWith(aNode(1));
    let done: () => void = () => undefined;
    store.changedMuch();
    store.changedMuch(new Promise<void>((resolve) => (done = resolve)));
    await parts[1]?.answer(aPart([aNode(2)]));
    expect(titles()).toEqual(["Page 2"]);
    await parts[2]?.answer(aPart([aNode(3)]));
    expect(titles()).toEqual(["Page 2"]);
    done();
    await settled();
    expect(titles()).toEqual(["Page 3"]);
  });

  it("shows the tree in the same step as what is read alongside it", async () => {
    const { store, parts, titles, views } = await loadedWith(aNode(1));
    let done: () => void = () => undefined;
    store.reload(new Promise<void>((resolve) => (done = resolve)));
    await parts[1]?.answer(aPart([aNode(2)]));
    expect(titles()).toEqual(["Page 1"]);
    expect(views).toHaveLength(0);
    done();
    await settled();
    expect(titles()).toEqual(["Page 2"]);
    expect(views).toHaveLength(1);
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
    const reading = readTree(source, new AbortController().signal, { limit: 3 });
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
  it("asks for the same part again later, and keeps the parts that had arrived", async () => {
    const { store, parts, retry, titles } = aStore();
    /** Lets the time until the next attempt pass. */
    const later = async () => {
      retry.mock.lastCall?.[0]();
      await settled();
    };
    store.reload();
    await parts[0]?.answer(aPart([aNode(1), aNode(2)], aNode(2)));
    await parts[1]?.fail(new Error("no network"));
    expect(store.view()).toMatchObject({ loaded: false, failed: true });
    expect(retry).toHaveBeenCalledExactlyOnceWith(expect.any(Function), 1);
    expect(parts).toHaveLength(2);

    await later();
    expect(parts[2]?.question).toBe(page(2));
    await parts[2]?.fail(new Error("no network"));
    expect(retry).toHaveBeenLastCalledWith(expect.any(Function), 2);

    await later();
    await parts[3]?.answer(aPart([aNode(3)]));
    expect(store.view()).toMatchObject({ loaded: true, failed: false });
    expect(titles()).toEqual(["Page 1", "Page 2", "Page 3"]);
    expect(parts.map(({ question }) => question)).toEqual([null, page(2), page(2), page(2)]);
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
