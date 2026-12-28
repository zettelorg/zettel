import { describe, expect, it } from "vitest";

import type { StoredFile } from "@/api/types";
import { testId } from "@/test/ids";

import * as Y from "yjs";

import { bodyOf } from "../collab/body";
import type { FileStore } from "../ui/files/store";
import { sharedFiles, uploadsOf } from "../ui/files/lazy";
import { upload } from "../ui/files/uploads";
import { fetched } from "../ui/lazy";
import { WARM_PAGES } from "./pool";
import type { Session } from "./session";
import { openPool as open, page, typeInto, W } from "./testing/pool";
import { madeId } from "../schema/ids";

// What sends files is fetched when a page first has one. These tests begin with it there.
await fetched(sharedFiles);

let arrived: (stored: StoredFile) => void = () => undefined;
const stored: StoredFile = {
  id: testId("FileId", 1),
  name: "x.txt",
  kind: "document",
  size_bytes: 1,
};
const files: FileStore = {
  page: page(1),
  url: () => "",
  list: () => Promise.resolve([]),
  copy: () => Promise.resolve([]),
  upload: () => new Promise((resolve) => (arrived = resolve)),
};

/** An upload that the test ends. */
function uploading(session: Session) {
  upload(session.document, files, madeId("a"), new File(["x"], "x.txt"));
  return () => arrived(stored);
}

/** Puts a picture block without a file at the end of the page, as the editor would. */
function addImage(session: Session, id: string): void {
  const block = new Y.XmlElement("image");
  block.setAttribute("id", id);
  const body = bodyOf(session.document);
  session.document.transact(() => body.insert(body.length, [block]));
}

describe("a file on its way to a page", () => {
  it("keeps its page open, whatever else is opened, and no longer once it has arrived", async () => {
    const { site, pool } = open();
    const held = pool.hold(W, page(1));
    await site.quiet();
    const arrive = uploading(held.session);
    held.release();
    for (let n = 2; n <= WARM_PAGES + 3; n += 1) pool.hold(W, page(n)).release();
    expect(pool.get(page(1)) !== null).toBe(true);
    arrive();
    await site.quiet();
    pool.hold(W, page(20)).release();
    expect(pool.get(page(1)) !== null).toBe(false);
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

  it("keeps a page that has stopped, as long as the file is on its way", async () => {
    const { site, pool } = open();
    const held = pool.hold(W, page(1));
    await site.quiet();
    const arrive = uploading(held.session);
    site.server(page(1)).closeAll(4400);
    await site.quiet();
    held.release();
    expect(pool.get(page(1)) !== null).toBe(true);
    arrive();
    await site.quiet();
    // Whoever opens it again now gets a new start.
    expect(pool.hold(W, page(1)).session).not.toBe(held.session);
  });

  it("arrives in the document that took the place of the one it was sent for", async () => {
    const { site, pool } = open();
    const { session } = pool.hold(W, page(1));
    await site.quiet();
    const picture = (): unknown => bodyOf(session.document).get(2).getAttribute("fileId");
    // A picture block that the server has, and the file for it on its way.
    addImage(session, "pic");
    await site.quiet();
    const first = session.document;
    upload(first, files, madeId("pic"), new File(["x"], "x.png", { type: "image/png" }));
    expect(uploadsOf(first).pending()).toBe(1);
    // The page starts over: another document, with the same blocks.
    site.server(page(1)).closeAll(4412);
    await site.quiet();
    expect(session.document).not.toBe(first);
    expect(first.isDestroyed).toBe(true);
    expect(uploadsOf(session.document).pending()).toBe(1);
    expect(picture()).toBeUndefined();
    arrived(stored);
    await site.quiet();
    expect(uploadsOf(session.document).pending()).toBe(0);
    expect(picture()).toBe(stored.id);
    // And it is a change like any other: the server has it.
    expect(session.hasUnsent).toBe(false);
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
    expect(pool.get(page(1)) !== null).toBe(true);
    second.release();
    expect(pool.get(page(1)) !== null).toBe(false);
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
