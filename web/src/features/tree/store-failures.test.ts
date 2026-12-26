import { describe, expect, it } from "vitest";

import { ApiError } from "@/api/errors";
import { testId } from "@/test/ids";

import { aStore, loadedWith } from "./store-testing";
import { aNode, aPart, settled } from "./testing";

const page = (n: number) => testId("PageId", n);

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
    await parts[0]?.fail(
      new ApiError(status, code, { code, message: code, field: null, made: null }),
    );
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
