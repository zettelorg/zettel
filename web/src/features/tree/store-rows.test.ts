import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { buildTree, patchTree } from "./model";
import { aStore, loadedWith } from "./store-testing";
import { aChild, aNode, aPart, inPage } from "./testing";

const page = (n: number) => testId("PageId", n);
/** Page 1 is a database, and a row of it is a page below it. */
const database = aNode(1, { kind: "database" });
const row = (n: number, title = `Row ${n}`) => aChild(n, 1, { title });

describe("a database in the tree", () => {
  it("lists nothing below it, and is still what is above its row", () => {
    const tree = buildTree([database, row(5), aNode(2), aChild(3, 2)]);
    expect(tree.childrenOf(inPage(1))).toEqual([]);
    expect(tree.childrenOf(inPage(2)).map(({ id }) => id)).toEqual([page(3)]);
    expect(tree.ancestors(page(5)).map(({ id }) => id)).toEqual([page(1)]);
  });

  it("lists nothing below it after a change either", () => {
    const tree = patchTree(buildTree([database]), [row(5)], []);
    expect(tree.byId.has(page(5))).toBe(true);
    expect(tree.childrenOf(inPage(1))).toEqual([]);
  });
});

describe("the rows of a database", () => {
  it("stay out of the tree when an event names one", async () => {
    const { store, pages, hooks } = await loadedWith(database, aNode(2));
    store.changed([page(5), page(2)]);
    await pages[0]?.answer([row(5), aNode(2, { title: "Renamed" })]);
    const { tree } = store.view();
    expect(tree.byId.has(page(5))).toBe(false);
    expect(tree.byId.get(page(2))?.title).toBe("Renamed");
    expect(hooks.appeared).not.toHaveBeenCalled();
  });

  it("stay out when the database comes with them in one answer", async () => {
    const { store, pages } = await loadedWith(aNode(2));
    store.changed([page(1), page(5)]);
    await pages[0]?.answer([database, row(5)]);
    expect([...store.view().tree.byId.keys()]).toEqual([page(2), page(1)]);
  });

  it("the one that is open is asked for, and kept as it changes", async () => {
    const { store, pages } = await loadedWith(database);
    store.want(page(5));
    expect(pages[0]?.question).toEqual([page(5)]);
    await pages[0]?.answer([row(5)]);
    expect(store.view().tree.ancestors(page(5))).toEqual([database]);

    store.changed([page(5)]);
    await pages[1]?.answer([row(5, "Renamed")]);
    expect(store.view().tree.byId.get(page(5))?.title).toBe("Renamed");
  });

  it("the one that is open is asked for once the tree is there", async () => {
    const { store, parts, pages } = aStore();
    store.want(page(5));
    store.reload();
    expect(pages).toHaveLength(0);
    await parts[0]?.answer(aPart([database]));
    expect(pages[0]?.question).toEqual([page(5)]);
    await pages[0]?.answer([row(5)]);
    expect(store.view().tree.byId.has(page(5))).toBe(true);
  });

  it("the one that is open stays when the tree is read again, and is asked for again", async () => {
    const { store, parts, pages, hooks } = await loadedWith(database);
    store.want(page(5));
    await pages[0]?.answer([row(5)]);
    hooks.gone.mockClear();

    store.reload();
    await parts[1]?.answer(aPart([database]));
    expect(store.view().tree.byId.has(page(5))).toBe(true);
    expect(hooks.gone).not.toHaveBeenCalled();
    expect(pages[1]?.question).toEqual([page(5)]);

    // It is gone for the reader meanwhile: the answer says so, and so does the tree.
    await pages[1]?.answer([]);
    expect(store.view().tree.byId.has(page(5))).toBe(false);
    expect(hooks.gone).toHaveBeenCalledWith([page(5)]);
  });

  it("the one that was open leaves the tree, and nothing of it is forgotten", async () => {
    const { store, pages, hooks, views } = await loadedWith(database);
    const unwant = store.want(page(5));
    const second = store.want(page(5));
    await pages[0]?.answer([row(5)]);

    unwant();
    expect(store.view().tree.byId.has(page(5))).toBe(true);
    views.length = 0;
    second();
    expect(store.view().tree.byId.has(page(5))).toBe(false);
    expect(views).toHaveLength(1);
    // The row is still there for the reader: its place among the recent pages stays.
    expect(hooks.gone).not.toHaveBeenCalled();
  });

  it("a page that is no row stays in the tree when its screen closes", async () => {
    const { store, pages } = await loadedWith(database, aNode(2));
    const unwant = store.want(page(2));
    expect(pages).toHaveLength(0);
    unwant();
    expect(store.view().tree.byId.has(page(2))).toBe(true);
  });
});
