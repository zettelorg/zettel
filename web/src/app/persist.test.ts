import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { restoredTreeHead } from "@/api/boundary";
import { keys } from "@/api/keys";
import { BUILD } from "@/lib/build";
import { aNode, aSpace, manyNodes } from "@/test/pages";
import { signedIn } from "@/test/people";

import { MAX_AGE_MS, TREE_PART } from "./persist-store";
import {
  anasKey,
  anasPage,
  anasTree,
  answer,
  aPage,
  copyOnDisk,
  diary,
  disk,
  emptyDisk,
  everything,
  family,
  nextPage,
  savedKeys,
  titlesIn,
  tree,
} from "./persist-testing";

vi.mock("idb-keyval", async () => (await import("./disk-testing")).keyval);

beforeEach(emptyDisk);

afterEach(() => {
  vi.useRealTimers();
});

describe("what is kept on this browser's disk", () => {
  it("is the session, the spaces, recent pages and favourites in one copy, and the tree by itself", async () => {
    const { client, keeper } = await anasPage();
    client.setQueryData(keys.members(family), []);
    client.setQueryData(keys.page(family, diary.id), { secret: true });
    await keeper.flush();
    expect([...disk.store.keys()].sort()).toEqual([anasKey, anasTree, `${anasTree}:0`]);
    expect(savedKeys()).toEqual([
      keys.session,
      keys.recent(family),
      keys.favorites(family),
      keys.spaces(family),
    ]);
    expect(copyOnDisk()?.buster).toBe(BUILD);
    expect(restoredTreeHead(disk.store.get(anasTree))).toMatchObject({ parts: 1, pages: 1 });
    expect(disk.store.get(`${anasTree}:0`)).toEqual([diary]);
  });

  it("is read back by the next page, which then asks whether the session still holds", async () => {
    await anasPage();
    const next = aPage();
    await next.keeper.start();
    // The person and their lists are there when the start is done, the tree a moment later.
    expect(next.client.getQueryData(keys.session)).toEqual(signedIn());
    expect(next.client.getQueryData(keys.spaces(family))).toEqual([aSpace(1)]);
    expect(next.confirm).toHaveBeenCalledOnce();
    await next.keeper.flush();
    expect(titlesIn(next.client)).toEqual(["Ana's diary"]);
  });

  it("is read back for the workspace used last when the address names none", async () => {
    await anasPage();
    const next = await nextPage(null);
    expect(titlesIn(next.client)).toEqual(["Ana's diary"]);
  });

  it("does not put a saved tree over one that the server sent meanwhile", async () => {
    await anasPage();
    const next = aPage();
    await next.keeper.start();
    next.client.setQueryData(keys.tree(family), tree(aNode(2, { title: "Newer" })));
    await next.keeper.flush();
    expect(titlesIn(next.client)).toEqual(["Newer"]);
  });

  it("is written a while after a change, and once more when the page is about to go", async () => {
    vi.useFakeTimers();
    const { client } = await anasPage();
    const onDisk = () => JSON.stringify(disk.store.get(anasKey));
    await answer(client, keys.recent(family), ["opened a page"]);
    await vi.advanceTimersByTimeAsync(100);
    expect(onDisk()).not.toContain("opened a page");
    await vi.advanceTimersByTimeAsync(5000);
    expect(onDisk()).toContain("opened a page");

    await answer(client, keys.recent(family), ["and another"]);
    window.dispatchEvent(new Event("pagehide"));
    await vi.advanceTimersByTimeAsync(0);
    expect(onDisk()).toContain("and another");
  });

  it("is dropped when it is from another build, or no copy at all", async () => {
    for (const bad of [{ buster: "an older build" }, { clientState: null }]) {
      await anasPage();
      disk.store.set(anasKey, { ...copyOnDisk(), ...bad });
      const next = await nextPage();
      expect(everything(next.client)).toEqual([]);
      expect(disk.store.size).toBe(0);
      expect(next.confirm).not.toHaveBeenCalled();
    }
  });
});

describe("how long a copy lasts", () => {
  const days = (count: number) => count * 24 * 60 * 60 * 1000;

  it("is seven days from the server's last answer, however often it is read meanwhile", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date("2026-12-01T09:00:00Z"));
    await anasPage();
    const written = copyOnDisk()?.timestamp;
    // Opened every two days, without the server: each start reads the copy, and none renews it.
    for (const day of [2, 4, 6]) {
      vi.setSystemTime(new Date("2026-12-01T09:00:00Z").getTime() + days(day));
      const next = await nextPage();
      expect(titlesIn(next.client)).toEqual(["Ana's diary"]);
      // What the page itself puts into its cache is no answer of the server.
      next.client.setQueryData(keys.spaces(family), [aSpace(1), aSpace(2)]);
      await next.keeper.flush();
      expect(copyOnDisk()?.timestamp).toBe(written);
    }
    vi.setSystemTime(new Date("2026-12-01T09:00:00Z").getTime() + MAX_AGE_MS + 1000);
    const late = await nextPage();
    expect(everything(late.client)).toEqual([]);
    expect(disk.store.size).toBe(0);
  });

  it("starts anew with every answer of the server", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date("2026-12-01T09:00:00Z"));
    await anasPage();
    vi.setSystemTime(new Date("2026-12-05T09:00:00Z"));
    const next = await nextPage();
    await answer(next.client, keys.recent(family), []);
    await next.keeper.flush();
    expect(copyOnDisk()?.timestamp).toBe(new Date("2026-12-05T09:00:00Z").getTime());
  });

  it("starts without the server as often as it is opened: a question that failed forgets no answer", async () => {
    await anasPage();
    for (const _ of [1, 2, 3]) {
      const next = await nextPage();
      // The server cannot be reached: who is signed in is asked, and the question fails.
      await answer(next.client, keys.session, Promise.reject(new Error("offline"))).catch(
        () => undefined,
      );
      await next.keeper.flush();
      expect(next.client.getQueryData(keys.session)).toEqual(signedIn());
      expect(savedKeys()).toContainEqual(keys.session);
    }
    // And when the server is back, another answer is kept with it.
    const online = await nextPage();
    await answer(online.client, keys.session, Promise.reject(new Error("offline"))).catch(
      () => undefined,
    );
    await answer(online.client, keys.recent(family), []);
    await online.keeper.flush();
    expect(savedKeys()).toContainEqual(keys.session);
    const again = await nextPage();
    expect(again.client.getQueryState(keys.session)).toMatchObject({ status: "success" });
  });
});

describe("the tree, which is large", () => {
  it("is not written again when a list changes, as with every page that is opened", async () => {
    const { client, keeper } = await anasPage();
    disk.written.length = 0;
    await answer(client, keys.recent(family), [{ page_id: diary.id }]);
    await keeper.flush();
    expect(disk.written).toEqual([anasKey]);
  });

  it("is written when it has not changed for a while, not with each change", async () => {
    vi.useFakeTimers();
    const { client } = await anasPage();
    disk.written.length = 0;
    for (const n of [2, 3, 4]) {
      client.setQueryData(keys.tree(family), tree(diary, aNode(n)));
      await vi.advanceTimersByTimeAsync(4000);
    }
    expect(disk.written.filter((key) => key.startsWith(anasTree))).toEqual([]);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(disk.written.filter((key) => key === anasTree)).toHaveLength(1);
  });

  it("is written at the latest a minute after a change, however many follow", async () => {
    vi.useFakeTimers();
    const { client } = await anasPage();
    disk.written.length = 0;
    for (let second = 0; second < 70; second += 5) {
      client.setQueryData(keys.tree(family), tree(diary, aNode(100 + second)));
      await vi.advanceTimersByTimeAsync(5000);
    }
    expect(disk.written.filter((key) => key === anasTree)).toHaveLength(1);
  });

  it("is cut into parts, and read back whole", async () => {
    const { client, keeper } = await anasPage();
    const many = manyNodes(TREE_PART * 2 + 5);
    client.setQueryData(keys.tree(family), tree(...many));
    await keeper.flush();
    expect(restoredTreeHead(disk.store.get(anasTree))).toMatchObject({
      parts: 3,
      pages: many.length,
    });
    const next = await nextPage();
    expect(titlesIn(next.client)).toHaveLength(many.length);

    // A tree that got shorter leaves no part of the longer one behind.
    next.client.setQueryData(keys.tree(family), tree(diary));
    await answer(next.client, keys.recent(family), []);
    await next.keeper.flush();
    expect([...disk.store.keys()].sort()).toEqual([anasKey, anasTree, `${anasTree}:0`]);
  });

  it("is no tree when not all of it was written", async () => {
    const { client, keeper } = await anasPage();
    client.setQueryData(keys.tree(family), tree(...manyNodes(TREE_PART + 1)));
    await keeper.flush();
    disk.store.delete(`${anasTree}:1`);
    const next = await nextPage();
    expect(titlesIn(next.client)).toBeUndefined();
    expect(next.client.getQueryData(keys.session)).toEqual(signedIn());
  });
});
