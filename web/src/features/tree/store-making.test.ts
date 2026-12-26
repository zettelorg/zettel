import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { placeholder, type PendingOp } from "./pending";
import { aStore, loadedWith } from "./store-testing";
import { aNode, aPart } from "./testing";

const page = (n: number) => testId("PageId", n);
const space1 = { in: "space", space_id: testId("SpaceId", 1) } as const;

/** A store with page 1, and a page that is being made after it. */
async function making() {
  const made = await loadedWith(aNode(1));
  const node = placeholder(made.store.view().tree, space1, "");
  const op: PendingOp = { op: "create", node, parent: space1, order: { to: "last" } };
  made.store.begin(op);
  const ticket = made.store.ticket();
  const ids = () =>
    made.store
      .view()
      .tree.childrenOf(space1)
      .map(({ id }) => id);
  return { ...made, op, ticket, ids, temp: node.id };
}

describe("a page that is being made", () => {
  it("shows once when the socket tells of it before the server has answered", async () => {
    const { store, pages, op, ticket, ids, temp } = await making();
    store.changed([page(9)]);
    await pages[0]?.answer([aNode(9)]);
    expect(ids()).toEqual([page(1), temp]);

    // The answer is older than what the socket said, so the page is asked for once more.
    store.settle(op, ticket, [aNode(9)], []);
    expect(ids()).toEqual([page(1), temp]);
    await pages[1]?.answer([aNode(9, { title: "Named meanwhile" })]);
    expect(ids()).toEqual([page(1), page(9)]);
    expect(store.view().ops).toEqual([]);
    expect(store.view().tree.byId.get(page(9))?.title).toBe("Named meanwhile");
  });

  it("holds back what others made meanwhile, and shows it with the answer", async () => {
    const { store, pages, op, ticket, ids, temp, views } = await making();
    store.changed([page(7)]);
    await pages[0]?.answer([aNode(7)]);
    expect(ids()).toEqual([page(1), temp]);

    views.length = 0;
    store.settle(op, ticket, [aNode(9)], []);
    expect(views).toHaveLength(1);
    expect(ids()).toEqual([page(1), page(7), page(9)]);
  });

  it("shows what was held back when the server refuses the new page", async () => {
    const { store, pages, op, ticket, ids } = await making();
    store.changed([page(7)]);
    await pages[0]?.answer([aNode(7)]);
    store.fail(op, ticket);
    expect(ids()).toEqual([page(1), page(7)]);
  });

  it("holds back nothing about pages it has, and forgets a held page that is taken away", async () => {
    const { store, pages, op, ticket, ids, temp } = await making();
    store.changed([page(1), page(7)]);
    await pages[0]?.answer([aNode(1, { title: "Renamed" }), aNode(7)]);
    expect(store.view().tree.byId.get(page(1))?.title).toBe("Renamed");
    store.removed([page(7)]);
    store.fail(op, ticket);
    expect(ids()).toEqual([page(1)]);
    expect(ids()).not.toContain(temp);
  });

  it("holds back nothing once no page is being made", async () => {
    const { store, pages, ids } = aStoreWith();
    store.changed([page(7)]);
    await pages[0]?.answer([aNode(7)]);
    expect(ids()).toEqual([page(7)]);
  });
});

function aStoreWith() {
  const made = aStore();
  made.store.reload();
  void made.parts[0]?.answer(aPart([]));
  const ids = () =>
    made.store
      .view()
      .tree.childrenOf(space1)
      .map(({ id }) => id);
  return { ...made, ids };
}

describe("pages that appear", () => {
  it("are told of, since a favourite or a recent page may be among them", async () => {
    const { store, pages, hooks, parts } = await loadedWith(aNode(1));
    store.changed([page(1), page(2)]);
    await pages[0]?.answer([aNode(1), aNode(2)]);
    expect(hooks.appeared).toHaveBeenCalledExactlyOnceWith([page(2)]);

    store.reload();
    await parts[1]?.answer(aPart([aNode(2), aNode(3)]));
    expect(hooks.appeared).toHaveBeenLastCalledWith([page(3)]);
  });

  it("are not told of when the tree is read for the first time", async () => {
    const { hooks } = await loadedWith(aNode(1), aNode(2));
    expect(hooks.appeared).not.toHaveBeenCalled();
  });
});
