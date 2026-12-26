import { describe, expect, it } from "vitest";

import type { StoredFile } from "@/api/types";
import { testId } from "@/test/ids";

import type { FileStore } from "../ui/files/store";
import { upload } from "../ui/files/uploads";
import { WARM_PAGES } from "./pool";
import type { Session } from "./session";
import { openPool as open, page, typeInto, W } from "./testing/pool";

describe("a file on its way to a page", () => {
  /** An upload that the test ends. */
  function uploading(session: Session) {
    let arrive: (stored: StoredFile) => void = () => undefined;
    const files: FileStore = {
      page: session.page,
      url: () => "",
      list: () => Promise.resolve([]),
      copy: () => Promise.resolve([]),
      upload: () => new Promise((resolve) => (arrive = resolve)),
    };
    upload(session.document, files, "a", new File(["x"], "x.txt"));
    const stored: StoredFile = {
      id: testId("FileId", 1),
      name: "x.txt",
      kind: "document",
      size_bytes: 1,
    };
    return () => arrive(stored);
  }

  it("keeps its page open, whatever else is opened, and no longer once it has arrived", async () => {
    const { site, pool } = open();
    const held = pool.hold(W, page(1));
    await site.quiet();
    const arrive = uploading(held.session);
    held.release();
    for (let n = 2; n <= WARM_PAGES + 3; n += 1) pool.hold(W, page(n)).release();
    expect(pool.has(page(1))).toBe(true);
    arrive();
    await site.quiet();
    pool.hold(W, page(20)).release();
    expect(pool.has(page(1))).toBe(false);
  });

  it("makes the browser ask before the tab is closed", async () => {
    const { site, pool } = open();
    const held = pool.hold(W, page(1));
    await site.quiet();
    const leave = () => {
      const event = new Event("beforeunload", { cancelable: true });
      window.dispatchEvent(event);
      return event.defaultPrevented;
    };
    expect(leave()).toBe(false);
    const arrive = uploading(held.session);
    expect(leave()).toBe(true);
    arrive();
    await site.quiet();
    expect(leave()).toBe(false);
  });
});

describe("a page that has stopped", () => {
  it("gets a new start when it is opened again, and not its old end", async () => {
    const { site, pool } = open();
    const first = pool.hold(W, page(1));
    await site.quiet();
    site.server(page(1)).closeAll(4404);
    await site.quiet();
    expect(first.session.view.phase).toEqual({ is: "stopped", why: "gone" });
    // While somebody looks at it, it is the page they see.
    const second = pool.hold(W, page(1));
    expect(second.session).toBe(first.session);
    first.release();
    expect(pool.has(page(1))).toBe(true);
    second.release();
    expect(pool.has(page(1))).toBe(false);
    const again = pool.hold(W, page(1));
    await site.quiet();
    expect(again.session).not.toBe(first.session);
    expect(again.session.view.save).toEqual({ is: "saved" });
  });

  it("stays as it is while it has changes that were not saved", async () => {
    const { site, pool } = open();
    site.options = { autosave: false };
    const held = pool.hold(W, page(1));
    await site.quiet();
    typeInto(held.session, " unsent");
    await site.quiet();
    site.server(page(1)).closeAll(4400);
    await site.quiet();
    held.release();
    expect(pool.hold(W, page(1)).session).toBe(held.session);
    expect(held.session.unsent).toEqual({ text: " unsent", others: 0 });
  });
});
