import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { restoredTreeHead } from "@/api/boundary";
import { keys } from "@/api/keys";
import { writeStored } from "@/lib/storage";
import { aSpace } from "@/test/pages";
import { signedIn } from "@/test/people";

import { MAX_AGE_MS } from "./persist-store";
import {
  ana,
  anasKey,
  anasPage,
  anasTree,
  answer,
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

const start = new Date("2026-12-01T09:00:00Z").getTime();
const days = (count: number) => count * 24 * 60 * 60 * 1000;
const onDay = (day: number) => {
  vi.setSystemTime(start + days(day));
};
const headOnDisk = () => restoredTreeHead(disk.store.get(anasTree));

beforeEach(() => {
  emptyDisk();
  vi.useFakeTimers({ toFake: ["Date"] });
  onDay(0);
});

afterEach(() => {
  vi.useRealTimers();
});

describe("how long a copy lasts", () => {
  it("is seven days from the last time the server named the person, however often it is read", async () => {
    await anasPage();
    const written = copyOnDisk()?.timestamp;
    // Opened every two days, without the server: each start reads the copy, and none renews it.
    for (const day of [2, 4, 6]) {
      onDay(day);
      const next = await nextPage();
      expect(titlesIn(next.client)).toEqual(["Ana's diary"]);
      // What the page itself puts into its cache is no answer of the server.
      next.client.setQueryData(keys.spaces(family), [aSpace(1), aSpace(2)]);
      await next.keeper.flush();
      expect(copyOnDisk()?.timestamp).toBe(written);
    }
    vi.setSystemTime(start + MAX_AGE_MS + 1000);
    const late = await nextPage();
    expect(everything(late.client)).toEqual([]);
    expect(disk.store.size).toBe(0);
  });

  it("starts anew when the server names the person, for the lists and for the tree", async () => {
    await anasPage();
    onDay(4);
    const next = await nextPage();
    await answer(next.client, keys.session, signedIn());
    await next.keeper.flush();
    expect(copyOnDisk()?.timestamp).toBe(start + days(4));
    // The tree was not written again, and is as good as the person's lists.
    expect(headOnDisk()?.timestamp).toBe(start + days(4));
    onDay(10);
    expect(titlesIn((await nextPage()).client)).toEqual(["Ana's diary"]);
  });

  it("does not start anew with any other answer", async () => {
    await anasPage();
    onDay(4);
    const next = await nextPage();
    await answer(next.client, keys.recent(family), []);
    next.client.setQueryData(keys.tree(family), tree(diary));
    await next.keeper.flush();
    expect(copyOnDisk()?.timestamp).toBe(start);
    expect(headOnDisk()?.timestamp).toBe(start);
  });

  it("nor with an answer that the session is over, however often the app is opened", async () => {
    await anasPage();
    for (const day of [2, 4, 6]) {
      onDay(day);
      const next = await nextPage();
      // The app keeps the person it knew, and the dialog asks to sign in again.
      next.session.ended = true;
      await answer(next.client, keys.session, signedIn());
      await answer(next.client, keys.recent(family), []);
      next.client.setQueryData(keys.tree(family), tree(diary));
      await next.keeper.flush();
      expect(copyOnDisk()?.timestamp).toBe(start);
      expect(headOnDisk()?.timestamp).toBe(start);
    }
    onDay(8);
    const late = await nextPage();
    late.session.ended = true;
    await answer(late.client, keys.session, signedIn());
    await late.keeper.flush();
    // No title is left on the disk: not in the lists, and not in the tree.
    expect(disk.store.size).toBe(0);
  });

  it("nor with one that names nobody", async () => {
    const { client, keeper } = await anasPage();
    onDay(3);
    await answer(client, keys.session, { state: "anonymous" });
    await answer(client, keys.recent(family), []);
    await keeper.flush();
    expect(copyOnDisk()?.timestamp).toBe(start);
  });

  it("starts without the server as often as it is opened: a question that failed forgets no answer", async () => {
    await anasPage();
    for (const day of [1, 2, 3]) {
      onDay(day);
      const next = await nextPage();
      // The server cannot be reached: who is signed in is asked, and the question fails.
      await answer(next.client, keys.session, Promise.reject(new Error("offline"))).catch(
        () => undefined,
      );
      await next.keeper.flush();
      expect(next.client.getQueryData(keys.session)).toEqual(signedIn());
      expect(savedKeys()).toContainEqual(keys.session);
      expect(copyOnDisk()?.timestamp).toBe(start);
    }
    const again = await nextPage();
    expect(again.client.getQueryState(keys.session)).toMatchObject({ status: "success" });
  });
});

describe("a page that stays open for days", () => {
  it("asks who is signed in again before it writes with a date of days ago, and once", async () => {
    const { client, keeper, confirm } = await anasPage();
    onDay(0.5);
    await answer(client, keys.recent(family), []);
    expect(confirm).not.toHaveBeenCalled();
    onDay(2);
    await answer(client, keys.recent(family), []);
    await answer(client, keys.favorites(family), []);
    expect(confirm).toHaveBeenCalledOnce();
    // The server names her, and what is on the disk is dated by that.
    await answer(client, keys.session, signedIn());
    await keeper.flush();
    expect(copyOnDisk()?.timestamp).toBe(start + days(2));
    expect(headOnDisk()?.timestamp).toBe(start + days(2));
  });
});

describe("what is too old, at the start of any page", () => {
  const garden = `zettel:${ana.user_id}:garden`;

  it("goes with its tree, whatever workspace the page shows", async () => {
    await anasPage();
    disk.store.set(garden, { ...copyOnDisk(), timestamp: start - MAX_AGE_MS - 1000 });
    disk.store.set(`${garden}:tree`, disk.store.get(anasTree));
    disk.store.set(`${garden}:tree:0`, disk.store.get(`${anasTree}:0`));
    await nextPage();
    expect([...disk.store.keys()].sort()).toEqual([anasKey, anasTree, `${anasTree}:0`]);
  });

  it("goes when the page shows no workspace at all, as the account's pages do", async () => {
    await anasPage();
    writeStored("cache", "");
    onDay(8);
    await nextPage(null);
    expect(disk.store.size).toBe(0);
  });

  it("is a tree whose head is older than seven days, although the lists are not", async () => {
    await anasPage();
    disk.store.set(anasTree, { ...headOnDisk(), timestamp: start - MAX_AGE_MS - 1000 });
    const next = await nextPage();
    expect([...disk.store.keys()]).toEqual([anasKey]);
    expect(titlesIn(next.client)).toBeUndefined();
  });

  it("is a tree without a head, and one whose lists are gone", async () => {
    await anasPage();
    disk.store.delete(anasTree);
    disk.store.set(`${garden}:tree`, headOnDisk());
    disk.store.set(`${garden}:tree:0`, [diary]);
    await nextPage();
    expect([...disk.store.keys()]).toEqual([anasKey]);
  });
});
