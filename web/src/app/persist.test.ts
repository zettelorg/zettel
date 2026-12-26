import { QueryClient } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { restored } from "@/api/boundary";
import { keys } from "@/api/keys";
import type { PageNode } from "@/api/types";
import { BUILD } from "@/lib/build";
import { runErasers } from "@/lib/erasers";
import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aNode, aSpace } from "@/test/pages";
import { aPerson, aWorkspace, signedIn } from "@/test/people";

import { claimBrowser } from "./erase";
import { CacheKeeper, MAX_AGE_MS } from "./persist";
import { queryClient } from "./query-client";
import { signOut } from "./session";

/** The browser's database, as `idb-keyval` keeps it in its default store. */
const disk = vi.hoisted(() => {
  /** While `busy` is set, a write waits for it, as one does behind another tab's. */
  const state: { store: Map<string, unknown>; broken: boolean; busy: Promise<void> | null } = {
    store: new Map(),
    broken: false,
    busy: null,
  };
  return state;
});

vi.mock("idb-keyval", () => {
  const unless = <Value>(value: () => Value) =>
    disk.broken
      ? Promise.reject(new DOMException("no", "InvalidStateError"))
      : Promise.resolve(value());
  return {
    get: (key: string) => unless(() => structuredClone(disk.store.get(key))),
    set: async (key: string, value: unknown) => {
      const copy = structuredClone(value);
      await disk.busy;
      return unless(() => void disk.store.set(key, copy));
    },
    del: (key: string) => unless(() => void disk.store.delete(key)),
    clear: () => unless(() => disk.store.clear()),
    keys: () => unless(() => [...disk.store.keys()]),
    delMany: (keys: string[]) => unless(() => keys.forEach((key) => disk.store.delete(key))),
  };
});
vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

const ana = aPerson();
const bob = aPerson({ user_id: testId("UserId", 2), display_name: "Bob" });
const family = testId("WorkspaceId", 1);
const anasKey = `zettel:${ana.user_id}:family`;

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

/** One page of the app: a cache of its own, and what keeps it on disk. */
function aPage(client = new QueryClient(), slug: string | null = "family") {
  const confirm = vi.fn();
  const keeper = new CacheKeeper({ client, slugInAddress: () => slug, confirm });
  return { client, keeper, confirm };
}

/** Ana's page with her workspace loaded, and saved. */
async function anasPage() {
  await claimBrowser(ana);
  const page = aPage();
  await page.keeper.start();
  page.client.setQueryData(keys.session, signedIn());
  page.client.setQueryData(keys.tree(family), tree(aNode(1, { title: "Ana's diary" })));
  page.client.setQueryData(keys.spaces(family), [aSpace(1)]);
  page.client.setQueryData(keys.recent(family), []);
  page.client.setQueryData(keys.favorites(family), []);
  await page.keeper.flush();
  return page;
}

const savedKeys = () =>
  restored(disk.store.get(anasKey))?.clientState.queries.map(({ queryKey }) => queryKey);
const titlesIn = (client: QueryClient) =>
  client.getQueryData<ReturnType<typeof tree>>(keys.tree(family))?.pages.map(({ title }) => title);

beforeEach(() => {
  disk.store.clear();
  disk.broken = false;
  disk.busy = null;
  database();
});

describe("what is kept on this browser's disk", () => {
  it("is the session, the tree, the spaces, recent pages and favourites, and nothing else", async () => {
    const { client, keeper } = await anasPage();
    client.setQueryData(keys.members(family), []);
    client.setQueryData(keys.page(family, aNode(1).id), { secret: true });
    client.setQueryData(keys.tree(testId("WorkspaceId", 2)), tree(aNode(7)));
    await keeper.flush();
    expect([...disk.store.keys()]).toEqual([anasKey]);
    expect(savedKeys()).toEqual([
      keys.session,
      keys.tree(family),
      keys.spaces(family),
      keys.recent(family),
      keys.favorites(family),
    ]);
    expect(restored(disk.store.get(anasKey))?.buster).toBe(BUILD);
  });

  it("is read back by the next page, which then asks whether the session still holds", async () => {
    await anasPage();
    const next = aPage();
    await next.keeper.start();
    expect(next.client.getQueryData(keys.session)).toEqual(signedIn());
    expect(titlesIn(next.client)).toEqual(["Ana's diary"]);
    expect(next.client.getQueryData(keys.spaces(family))).toEqual([aSpace(1)]);
    expect(next.confirm).toHaveBeenCalledOnce();
  });

  it("is read back for the workspace used last when the address names none", async () => {
    await anasPage();
    const next = aPage(new QueryClient(), null);
    await next.keeper.start();
    expect(titlesIn(next.client)).toEqual(["Ana's diary"]);
  });

  it("is written again after a change, not more often than it is told to", async () => {
    vi.useFakeTimers();
    try {
      const { client } = await anasPage();
      client.setQueryData(keys.tree(family), tree(aNode(1, { title: "Renamed" })));
      await vi.advanceTimersByTimeAsync(100);
      expect(JSON.stringify(disk.store.get(anasKey))).not.toContain("Renamed");
      await vi.advanceTimersByTimeAsync(5000);
      expect(JSON.stringify(disk.store.get(anasKey))).toContain("Renamed");
    } finally {
      vi.useRealTimers();
    }
  });

  it.each([
    ["another build", { buster: "an older build" }],
    ["more than seven days ago", { timestamp: Date.now() - MAX_AGE_MS - 1000 }],
  ])("is dropped when it is from %s", async (_, change) => {
    await anasPage();
    disk.store.set(anasKey, { ...restored(disk.store.get(anasKey)), ...change });
    const next = aPage();
    await next.keeper.start();
    expect(next.client.getQueryData(keys.session)).toBeUndefined();
    expect(disk.store.has(anasKey)).toBe(false);
    expect(next.confirm).not.toHaveBeenCalled();
  });

  it("is dropped when it is not a cache at all", async () => {
    await anasPage();
    disk.store.set(anasKey, { some: "thing" });
    const next = aPage();
    await next.keeper.start();
    expect(next.client.getQueryCache().getAll()).toEqual([]);
    expect(disk.store.has(anasKey)).toBe(false);
  });
});

describe("titles are the person's own", () => {
  it("another person never gets the first one's, also when nothing erased them", async () => {
    await anasPage();
    const anas = disk.store.get(anasKey);
    // Bob signs in. That erases the disk; here the erasing is undone, as if it had failed.
    await claimBrowser(bob);
    disk.store.set(anasKey, anas);
    const bobs = aPage();
    await bobs.keeper.start();
    expect(bobs.client.getQueryCache().getAll()).toEqual([]);
    expect(bobs.confirm).not.toHaveBeenCalled();
  });

  it("nor when the first one's cache lies under the second one's name", async () => {
    await anasPage();
    const anas = disk.store.get(anasKey);
    await claimBrowser(bob);
    disk.store.set(`zettel:${bob.user_id}:family`, anas);
    const bobs = aPage();
    await bobs.keeper.start();
    expect(bobs.client.getQueryCache().getAll()).toEqual([]);
    expect(disk.store.size).toBe(0);
  });

  it("are gone after a sign-out that the server never heard of, and are not written again", async () => {
    // The app's own cache, which is the one a sign-out is about.
    queryClient.clear();
    const page = await anasPage();
    queryClient.setQueryData(keys.session, signedIn());
    mockApi({ "POST /api/auth/logout": () => apiFailure("unavailable") });
    await expect(signOut()).rejects.toThrow();
    expect(disk.store.size).toBe(0);

    // The person is still signed in, and the page goes on: the tree changes.
    page.client.setQueryData(keys.tree(family), tree(aNode(1, { title: "Still private" })));
    await page.keeper.flush();
    expect(disk.store.size).toBe(0);
    // Not even by a page that is opened later reads anything back.
    const next = aPage();
    await next.keeper.start();
    expect(next.client.getQueryCache().getAll()).toEqual([]);
  });

  it("are not read back after a sign-out, even if the database could not be emptied", async () => {
    await anasPage();
    const { markSignedOut } = await import("@/lib/signed-out");
    markSignedOut();
    const next = aPage();
    await next.keeper.start();
    expect(next.client.getQueryCache().getAll()).toEqual([]);
    expect(disk.store.size).toBe(0);
  });

  it("are not written once the person's data was erased from the page", async () => {
    const { client, keeper } = await anasPage();
    disk.store.clear();
    await runErasers();
    client.setQueryData(keys.tree(family), tree(aNode(1, { title: "After the end" })));
    await keeper.flush();
    expect(disk.store.size).toBe(0);
  });

  it("are taken back when they were written while another tab erased the disk", async () => {
    const { client, keeper } = await anasPage();
    client.setQueryData(keys.tree(family), tree(aNode(1, { title: "Too late" })));
    // The other tab empties the database first and the storage after it. This write is asked for
    // in between, and the database does it after the emptying.
    let done: () => void = () => undefined;
    disk.busy = new Promise<void>((resolve) => (done = resolve));
    const written = keeper.flush();
    await Promise.resolve();
    disk.store.clear();
    window.localStorage.clear();
    done();
    await written;
    expect(disk.store.size).toBe(0);
  });

  it("are not kept for somebody the disk does not belong to", async () => {
    await claimBrowser(ana);
    const page = aPage();
    await page.keeper.start();
    page.client.setQueryData(keys.session, signedIn(bob));
    page.client.setQueryData(keys.tree(family), tree(aNode(1)));
    await page.keeper.flush();
    expect(disk.store.size).toBe(0);
  });
});

describe("when the person may no longer open what was saved", () => {
  it("erases the copy of a workspace they were removed from, and forgets its pages", async () => {
    const { client, keeper } = await anasPage();
    expect(disk.store.has(anasKey)).toBe(true);
    // The server answers who is signed in, and the workspace is no longer among theirs.
    client.setQueryData(keys.session, signedIn({ workspaces: [] }));
    await keeper.flush();
    expect(disk.store.has(anasKey)).toBe(false);
    expect(client.getQueryData(keys.tree(family))).toBeUndefined();
    expect(client.getQueryData(keys.recent(family))).toBeUndefined();
  });

  it("does the same when the copy was only just read back", async () => {
    await anasPage();
    const next = aPage();
    await next.keeper.start();
    expect(titlesIn(next.client)).toEqual(["Ana's diary"]);
    next.client.setQueryData(keys.session, signedIn({ workspaces: [] }));
    await next.keeper.flush();
    expect(disk.store.size).toBe(0);
    expect(titlesIn(next.client)).toBeUndefined();
  });

  it("keeps the copy of a workspace that only got another name", async () => {
    const { client, keeper } = await anasPage();
    client.setQueryData(
      keys.session,
      signedIn({ workspaces: [aWorkspace({ name: "The family" })] }),
    );
    await keeper.flush();
    expect(disk.store.has(anasKey)).toBe(true);
  });

  it("keeps everything while nobody is known to be signed in: an ended session is still theirs", async () => {
    const { client, keeper } = await anasPage();
    client.setQueryData(keys.session, { state: "anonymous" });
    await keeper.flush();
    expect(disk.store.has(anasKey)).toBe(true);
  });

  it("erases every copy when an answer says that the account is disabled", async () => {
    const { client, keeper } = await anasPage();
    disk.store.set(`zettel:${ana.user_id}:garden`, disk.store.get(anasKey));
    disk.store.set("somebody else's key", 1);
    const reset = client
      .getMutationCache()
      .build(client, { mutationFn: () => Promise.resolve({ account: "disabled" }) });
    await reset.execute(undefined);
    await keeper.flush();
    expect([...disk.store.keys()]).toEqual(["somebody else's key"]);
  });

  it("erases nothing for an answer about an account that is enabled", async () => {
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
  it("works without a cache", async () => {
    await claimBrowser(ana);
    disk.broken = true;
    const page = aPage();
    await expect(page.keeper.start()).resolves.toBeUndefined();
    page.client.setQueryData(keys.session, signedIn());
    page.client.setQueryData(keys.tree(family), tree(aNode(1)));
    await expect(page.keeper.flush()).resolves.toBeUndefined();
    // And it does not try again when the database is there later.
    disk.broken = false;
    page.client.setQueryData(keys.tree(family), tree(aNode(2)));
    await page.keeper.flush();
    expect(disk.store.size).toBe(0);
  });
});
