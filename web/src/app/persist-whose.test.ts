import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { keys } from "@/api/keys";
import { runErasers } from "@/lib/erasers";
import { markSignedOut } from "@/lib/signed-out";
import { testId, testSlug } from "@/test/ids";
import { aNode } from "@/test/pages";
import { aWorkspace, signedIn } from "@/test/people";

import { claimBrowser } from "./erase";
import { MAX_AGE_MS } from "./persist-store";
import {
  ana,
  anasKey,
  anasPage,
  anasTree,
  answer,
  aPage,
  bob,
  copyOnDisk,
  diary,
  disk,
  emptyDisk,
  everything,
  family,
  nextPage,
  titlesIn,
  tree,
} from "./persist-testing";

vi.mock("idb-keyval", async () => (await import("./disk-testing")).keyval);

beforeEach(emptyDisk);

afterEach(() => {
  vi.useRealTimers();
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
