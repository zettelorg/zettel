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

  // What leaves the tree is gone for the reader, and a row that was closed is not: its place among
  // the favourites and the recent pages stays.
  it("the one that was open stays when its screen closes, until it is gone for the reader", async () => {
    const { store, parts, pages, hooks } = await loadedWith(database);
    const unwant = store.want(page(5));
    await pages[0]?.answer([row(5)]);
    unwant();
    expect(store.view().tree.byId.has(page(5))).toBe(true);

    store.changed([page(5)]);
    await pages[1]?.answer([row(5, "Renamed")]);
    expect(store.view().tree.byId.get(page(5))?.title).toBe("Renamed");

    // A reading of the tree does not bring it: it is asked for, and stays.
    store.reload();
    await parts[1]?.answer(aPart([database]));
    expect(pages[2]?.question).toEqual([page(5)]);
    await pages[2]?.answer([row(5, "Renamed")]);
    expect(store.view().tree.byId.has(page(5))).toBe(true);
    expect(hooks.gone).not.toHaveBeenCalled();

    store.changed([page(5)]);
    await pages[3]?.answer([]);
    expect(store.view().tree.byId.has(page(5))).toBe(false);
    expect(hooks.gone).toHaveBeenCalledWith([page(5)]);
  });

  it("is not saved with the tree: the next visit asks for the one that it shows", async () => {
    const { store, pages } = await loadedWith(database, aChild(7, 5));
    store.want(page(7));
    await pages[0]?.answer([row(5)]);
    expect(store.snapshot().pages.map(({ id }) => id)).toEqual([page(1), page(7)]);
  });

  it("a page that is moved into a database stays as its row, and nothing of it is forgotten", async () => {
    const { store, pages, hooks } = await loadedWith(database, aNode(2));
    store.changed([page(2)]);
    await pages[0]?.answer([aChild(2, 1)]);
    const { tree } = store.view();
    expect(tree.ancestors(page(2))).toEqual([database]);
    expect(tree.childrenOf(inPage(1))).toEqual([]);
    expect(hooks.gone).not.toHaveBeenCalled();
  });

  it("a page below one that has become a database stays as its row, until it is gone", async () => {
    const { store, parts, pages, hooks } = await loadedWith(aNode(1), row(5), row(6));
    store.reload();
    await parts[1]?.answer(aPart([database]));
    expect(store.view().tree.byId.has(page(5))).toBe(true);
    expect(hooks.gone).not.toHaveBeenCalled();
    expect(pages[0]?.question).toEqual([page(5), page(6)]);
    await pages[0]?.answer([row(5)]);
    expect(hooks.gone).toHaveBeenCalledWith([page(6)]);
  });

  it("a row that is not there is asked for once", async () => {
    const { store, pages } = await loadedWith(database);
    store.want(page(5));
    await pages[0]?.answer([]);
    expect(store.view().tree.byId.has(page(5))).toBe(false);
    expect(pages).toHaveLength(1);
  });

  it("the one above an open page is held with it, so that the page says where it is", async () => {
    // The tree brings a page below a row, and not the row.
    const below = aChild(7, 5);
    const { store, pages, hooks } = await loadedWith(database, below);
    expect(store.view().tree.ancestors(page(7))).toEqual([]);

    const unwant = store.want(page(7));
    expect(pages[0]?.question).toEqual([page(5)]);
    await pages[0]?.answer([row(5)]);
    expect(store.view().tree.ancestors(page(7))).toEqual([database, row(5)]);
    expect(pages).toHaveLength(1);

    // An event about the row keeps it.
    store.changed([page(5)]);
    await pages[1]?.answer([row(5, "Renamed")]);
    expect(store.view().tree.byId.get(page(5))?.title).toBe("Renamed");

    unwant();
    expect(store.view().tree.ancestors(page(7))).toHaveLength(2);
    expect(hooks.gone).not.toHaveBeenCalled();
  });

  it("a row that is open brings the row above its database", async () => {
    // Database 8 is a page below row 5 of database 1, and row 9 is in it.
    const inner = aChild(8, 5, { kind: "database" });
    const { store, pages } = await loadedWith(database, inner);
    store.want(page(9));
    await pages[0]?.answer([aChild(9, 8)]);
    expect(pages[1]?.question).toEqual([page(5)]);
    await pages[1]?.answer([row(5)]);
    const above = store.view().tree.ancestors(page(9));
    expect(above.map(({ id }) => id)).toEqual([page(1), page(5), page(8)]);
  });

  it("a page that is no row stays in the tree when its screen closes", async () => {
    const { store, pages } = await loadedWith(database, aNode(2));
    const unwant = store.want(page(2));
    expect(pages).toHaveLength(0);
    unwant();
    expect(store.view().tree.byId.has(page(2))).toBe(true);
  });
});
