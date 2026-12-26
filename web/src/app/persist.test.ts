import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { restored, restoredTreeHead } from "@/api/boundary";
import { keys } from "@/api/keys";
import type { PageNode } from "@/api/types";
import { BUILD } from "@/lib/build";
import { runErasers } from "@/lib/erasers";
import { markSignedOut } from "@/lib/signed-out";
import { testId, testSlug } from "@/test/ids";
import { aNode, aSpace, manyNodes } from "@/test/pages";
import { aPerson, aWorkspace, signedIn } from "@/test/people";

import { CacheKeeper } from "./cache-keeper";
import { claimBrowser } from "./erase";
import { MAX_AGE_MS, TREE_PART } from "./persist-store";

/** The browser's database, as `idb-keyval` keeps it in its default store. */
const disk = vi.hoisted(() => {
  /** While `busy` is set, a write waits for it, as one does behind another tab's. */
  const state: {
    store: Map<string, unknown>;
    broken: boolean;
    busy: Promise<void> | null;
    written: string[];
  } = { store: new Map(), broken: false, busy: null, written: [] };
  return state;
});

vi.mock("idb-keyval", () => {
  const unless = <Value>(value: () => Value) =>
    disk.broken
      ? Promise.reject(new DOMException("no", "InvalidStateError"))
      : Promise.resolve(value());
  return {
    get: (key: string) => unless(() => structuredClone(disk.store.get(key))),
    getMany: (wanted: string[]) =>
      unless(() => wanted.map((key) => structuredClone(disk.store.get(key)))),
    set: async (key: string, value: unknown) => {
      const copy = structuredClone(value);
      await disk.busy;
      return unless(() => {
        disk.written.push(key);
        disk.store.set(key, copy);
      });
    },
    del: (key: string) => unless(() => void disk.store.delete(key)),
    delMany: (gone: string[]) => unless(() => gone.forEach((key) => disk.store.delete(key))),
    clear: () => unless(() => disk.store.clear()),
    keys: () => unless(() => [...disk.store.keys()]),
  };
});

const ana = aPerson();
const bob = aPerson({ user_id: testId("UserId", 2), display_name: "Bob" });
const family = testId("WorkspaceId", 1);
const anasKey = `zettel:${ana.user_id}:family`;
const anasTree = `${anasKey}:tree`;

/** A database that opens, for the code that asks before it erases. */
function database() {
  const open = () => {
    const request = Object.assign(new EventTarget(), { result: { close: vi.fn() }, error: null });
    queueMicrotask(() => request.dispatchEvent(new Event("success")));
    return request;
  };
  vi.stubGlobal("indexedDB", { open, deleteDatabase: vi.fn() });
}

const tree = (...pages: PageNode[]) => ({ pages, complete: true });
const diary = aNode(1, { title: "Ana's diary" });

/** One page of the app: a cache of its own, and what keeps it on disk. */
function aPage(client = new QueryClient(), slug: string | null = "family") {
  const confirm = vi.fn();
  const keeper = new CacheKeeper({ client, slugInAddress: () => slug, confirm });
  return { client, keeper, confirm };
}

/** The server answers a question of the page: the answer goes into the cache as one of its own. */
const answer = (client: QueryClient, key: readonly unknown[], data: unknown) =>
  client.query({ queryKey: key, queryFn: () => data, staleTime: 0, retry: false });

/** Ana's page with her workspace loaded from the server, and saved. */
async function anasPage(session = signedIn()) {
  await claimBrowser(ana);
  const page = aPage();
  await page.keeper.start();
  await answer(page.client, keys.session, session);
  await answer(page.client, keys.recent(family), []);
  await answer(page.client, keys.favorites(family), []);
  // The sidebar reads the tree and the spaces, and puts both into the cache.
  page.client.setQueryData(keys.spaces(family), [aSpace(1)]);
  page.client.setQueryData(keys.tree(family), tree(diary));
  await page.keeper.flush();
  return page;
}

/** The page that is opened next, in the same browser. */
async function nextPage(slug: string | null = "family") {
  const page = aPage(new QueryClient(), slug);
  await page.keeper.start();
  await page.keeper.flush();
  return page;
}

const copyOnDisk = () => restored(disk.store.get(anasKey));
const savedKeys = () => copyOnDisk()?.clientState.queries.map(({ queryKey }) => queryKey);
const titlesIn = (client: QueryClient) =>
  client.getQueryData<ReturnType<typeof tree>>(keys.tree(family))?.pages.map(({ title }) => title);
const everything = (client: QueryClient) =>
  client
    .getQueryCache()
    .getAll()
    .filter(({ state }) => state.data !== undefined);

beforeEach(() => {
  disk.store.clear();
  disk.written.length = 0;
  disk.broken = false;
  disk.busy = null;
  database();
});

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

describe("titles are the person's own", () => {
  it("another person never gets the first one's: what is not theirs is removed at the start", async () => {
    await anasPage();
    const anas = [...disk.store];
    // Bob signs in. That erases the disk; here the erasing is undone, as if it had failed.
    await claimBrowser(bob);
    for (const [key, value] of anas) disk.store.set(key, value);
    const bobs = await nextPage();
    expect(everything(bobs.client)).toEqual([]);
    expect(bobs.confirm).not.toHaveBeenCalled();
    expect(disk.store.size).toBe(0);
  });

  it("nor when the first one's copy lies under the second one's name", async () => {
    await anasPage();
    const anas = disk.store.get(anasKey);
    await claimBrowser(bob);
    // Everything else says that the disk is Bob's and may be read: only the copy itself does not.
    const bobsPage = aPage();
    await bobsPage.keeper.start();
    await answer(bobsPage.client, keys.session, signedIn(bob));
    disk.store.set(`zettel:${bob.user_id}:family`, anas);
    const bobs = await nextPage();
    expect(everything(bobs.client)).toEqual([]);
    expect(disk.store.size).toBe(0);
  });

  it("are all removed at the start when somebody signed out here, or the disk was erased", async () => {
    for (const erased of [
      () => markSignedOut(),
      () => window.localStorage.removeItem("zettel:cache"),
    ]) {
      await anasPage();
      erased();
      const next = await nextPage();
      expect(everything(next.client)).toEqual([]);
      expect(disk.store.size).toBe(0);
      window.localStorage.clear();
    }
  });

  it("are not written once the person's data was erased from the page", async () => {
    const { client, keeper } = await anasPage();
    disk.store.clear();
    await runErasers();
    await answer(client, keys.recent(family), [{ page_id: diary.id }]);
    client.setQueryData(keys.tree(family), tree(aNode(1, { title: "After the end" })));
    await keeper.flush();
    expect(disk.store.size).toBe(0);
  });

  it("are not written after the disk was erased under the page, as by another tab's sign-out", async () => {
    const { client, keeper } = await anasPage();
    disk.store.clear();
    window.localStorage.removeItem("zettel:cache");
    await answer(client, keys.recent(family), [{ page_id: diary.id }]);
    client.setQueryData(keys.tree(family), tree(aNode(1, { title: "Still private" })));
    await keeper.flush();
    expect(disk.store.size).toBe(0);
  });

  it("are taken back when they were written while another tab erased the disk", async () => {
    const { client, keeper } = await anasPage();
    await answer(client, keys.recent(family), [{ page_id: diary.id }]);
    client.setQueryData(keys.tree(family), tree(aNode(1, { title: "Too late" })));
    // The other tab empties the database first and the storage after it. These writes are asked
    // for in between, and the database does them after the emptying.
    let done: () => void = () => undefined;
    disk.busy = new Promise<void>((resolve) => (done = resolve));
    const written = keeper.flush();
    await Promise.resolve();
    disk.store.clear();
    window.localStorage.clear();
    done();
    disk.busy = null;
    await written;
    expect(disk.store.size).toBe(0);
  });

  it("are not kept for somebody the disk does not belong to", async () => {
    await claimBrowser(ana);
    const page = aPage();
    await page.keeper.start();
    await answer(page.client, keys.session, signedIn(bob));
    await answer(page.client, keys.recent(family), []);
    page.client.setQueryData(keys.tree(family), tree(diary));
    await page.keeper.flush();
    expect(disk.store.size).toBe(0);
  });
});

describe("when the person may no longer open what was saved", () => {
  const garden = aWorkspace({ id: testId("WorkspaceId", 2), slug: testSlug("garden") });

  it("removes the copy of a workspace they are no longer in, and forgets its pages", async () => {
    const { client, keeper } = await anasPage();
    await answer(client, keys.session, signedIn({ workspaces: [] }));
    await keeper.flush();
    expect(disk.store.size).toBe(0);
    expect(titlesIn(client)).toBeUndefined();
    expect(client.getQueryData(keys.recent(family))).toBeUndefined();
  });

  it("does the same for a copy of a workspace that is not open, whatever its age", async () => {
    await anasPage();
    const left = `zettel:${ana.user_id}:left-long-ago`;
    disk.store.set(left, copyOnDisk());
    disk.store.set(`${left}:tree`, disk.store.get(anasTree));
    disk.store.set(`${left}:tree:0`, [diary]);
    const next = await nextPage();
    // Until the server has said which workspaces are theirs, nothing is known about it.
    expect(disk.store.has(left)).toBe(true);
    await answer(next.client, keys.session, signedIn());
    await next.keeper.flush();
    expect([...disk.store.keys()].sort()).toEqual([anasKey, anasTree, `${anasTree}:0`]);
  });

  it("removes the copy of another workspace when it is too old, at the start", async () => {
    await anasPage();
    const old = `zettel:${ana.user_id}:garden`;
    disk.store.set(old, { ...copyOnDisk(), timestamp: Date.now() - MAX_AGE_MS - 1000 });
    disk.store.set(`${old}:tree`, disk.store.get(anasTree));
    await nextPage();
    expect([...disk.store.keys()].sort()).toEqual([anasKey, anasTree, `${anasTree}:0`]);
  });

  it("keeps the copy of a workspace that only got another name, and of the others they are in", async () => {
    const { client, keeper } = await anasPage(signedIn({ workspaces: [aWorkspace(), garden] }));
    disk.store.set(`zettel:${ana.user_id}:${garden.slug}`, copyOnDisk());
    await answer(
      client,
      keys.session,
      signedIn({ workspaces: [aWorkspace({ name: "The family" }), garden] }),
    );
    await keeper.flush();
    expect(disk.store.has(anasKey)).toBe(true);
    expect(disk.store.has(`zettel:${ana.user_id}:${garden.slug}`)).toBe(true);
  });

  it("keeps everything while nobody is known to be signed in: an ended session is still theirs", async () => {
    const { client, keeper } = await anasPage();
    await answer(client, keys.session, { state: "anonymous" });
    await keeper.flush();
    expect(disk.store.has(anasKey)).toBe(true);
    expect(disk.store.has(anasTree)).toBe(true);
  });

  it("removes every copy when an answer says that the account is disabled, and writes none again", async () => {
    const { client, keeper } = await anasPage();
    disk.store.set("somebody else's key", 1);
    const reset = client
      .getMutationCache()
      .build(client, { mutationFn: () => Promise.resolve({ account: "disabled" }) });
    await reset.execute(undefined);
    await answer(client, keys.recent(family), []);
    await keeper.flush();
    expect([...disk.store.keys()]).toEqual(["somebody else's key"]);
  });

  it("removes nothing for an answer about an account that is enabled", async () => {
    const { client, keeper } = await anasPage();
    const reset = client
      .getMutationCache()
      .build(client, { mutationFn: () => Promise.resolve({ account: "enabled" }) });
    await reset.execute(undefined);
    await keeper.flush();
    expect(disk.store.has(anasKey)).toBe(true);
  });
});

describe("a browser without a database, as some private windows are", () => {
  it("works without a copy", async () => {
    await claimBrowser(ana);
    disk.broken = true;
    const page = aPage();
    await expect(page.keeper.start()).resolves.toBeUndefined();
    await answer(page.client, keys.session, signedIn());
    await answer(page.client, keys.recent(family), []);
    page.client.setQueryData(keys.tree(family), tree(diary));
    await expect(page.keeper.flush()).resolves.toBeUndefined();
    // And it does not try again when the database is there later.
    disk.broken = false;
    await answer(page.client, keys.recent(family), []);
    await page.keeper.flush();
    expect(disk.store.size).toBe(0);
  });
});
