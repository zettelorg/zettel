import { atTop } from "@/test/pages";
import { describe, expect, it } from "vitest";

import type { TreeView } from "./store";
import { aStore } from "./store-testing";
import { aNode, aPart, aSpace } from "./testing";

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
    await parts[0]?.answer(aPart([aNode(1), aNode(2, atTop(aSpace(2).id))]));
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
