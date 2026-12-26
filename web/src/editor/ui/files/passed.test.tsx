import { act } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import * as Y from "yjs";

import { bodyOf } from "../../collab/body";
import { readBlocks } from "../../flat/model";
import { paste } from "../paste/testing";
import { caretAt, closePagesAfterEach, openStored, press, type OpenPage } from "../testing";
import { filesOrigin, passOn } from "./record";
import {
  fakeFiles,
  type FakeFiles,
  fileNumber,
  line,
  pageOf,
  pasteFiles,
  pdf,
  settle,
  stubPreviews,
} from "./testing";
import { uploadsOf } from "./uploads";

closePagesAfterEach();
beforeEach(() => {
  stubPreviews();
});

/** What the document itself says its blocks name: `null` for a block that names no file. */
const stored = (doc: Y.Doc): unknown[] =>
  bodyOf(doc)
    .toArray()
    .map((block): unknown =>
      "getAttribute" in block ? (block.getAttribute("fileId") ?? null) : null,
    );

/** A page "one" with a file below it that is on its way, and the caret in the line "one". */
function sending(): { files: FakeFiles; page: OpenPage } {
  const files = fakeFiles();
  const page = openStored(pageOf(line("one"), line("", "empty")), { ui: [{ files: files.store }] });
  caretAt(page, [1, 0]);
  pasteFiles(page, [pdf()]);
  return { files, page };
}

const choose = (page: OpenPage, index: number): void => {
  act(() => {
    page.editor.commands.setNodeSelection(readBlocks(page.editor.state.doc)[index]?.pos ?? 0);
  });
};

/**
 * The page is given up for another document of it, as when the server starts it over: the new one
 * has what the server had of the old one, the record of its files goes with it, and the old one ends.
 */
function givenUp(
  old: OpenPage,
  files: FakeFiles,
  saved = Y.encodeStateAsUpdate(old.doc),
): { next: OpenPage; writes: () => number } {
  let written = 0;
  const next = openStored(saved, {
    clientId: 300,
    ui: [{ files: files.store }],
    // Before anybody looks at the new document, as the session does it.
    prepare: (doc) => {
      doc.on("afterTransaction", (transaction: Y.Transaction) => {
        if (transaction.origin === filesOrigin) written += 1;
      });
      passOn(old.doc, doc);
    },
  });
  act(() => {
    old.editor.destroy();
    old.doc.destroy();
  });
  return { next, writes: () => written };
}

async function arrive(files: FakeFiles): Promise<void> {
  act(() => {
    files.pending[0]?.finish();
  });
  await settle();
}

describe("a file that is on its way while its document is given up for another", () => {
  it("is not stopped, and arrives once in the block of the document that is there then", async () => {
    const { files, page } = sending();
    const { next, writes } = givenUp(page, files);
    expect(files.pending[0]?.signal.aborted).toBe(false);
    expect(uploadsOf(next.doc).pending()).toBe(1);
    await arrive(files);
    expect(stored(next.doc)).toEqual([null, fileNumber(100), null]);
    expect(writes()).toBe(1);
    expect(uploadsOf(next.doc).pending()).toBe(0);
  });

  it("arrives in the block and in its duplicate, made before the document was given up", async () => {
    const { files, page } = sending();
    choose(page, 1);
    press(page, "Mod-d");
    const { next, writes } = givenUp(page, files);
    await arrive(files);
    expect(stored(next.doc)).toEqual([null, fileNumber(100), fileNumber(100), null]);
    expect(writes()).toBe(1);
  });

  it("arrives in a duplicate that is made in the new document", async () => {
    const { files, page } = sending();
    const { next, writes } = givenUp(page, files);
    choose(next, 1);
    press(next, "Mod-d");
    expect(next.editor.view.dom.querySelectorAll("[role=progressbar]")).toHaveLength(2);
    await arrive(files);
    expect(stored(next.doc)).toEqual([null, fileNumber(100), fileNumber(100), null]);
    expect(writes()).toBe(1);
  });

  it("arrives in the block that was cut from the old document and pasted into the new one", async () => {
    const { files, page } = sending();
    const { doc } = page.editor.state;
    const block = readBlocks(doc)[1];
    const cut = page.editor.view.serializeForClipboard(doc.slice(block?.pos ?? 0, block?.end ?? 0));
    act(() => {
      page.editor.commands.deleteRange({ from: block?.pos ?? 0, to: block?.end ?? 0 });
    });
    expect(stored(page.doc)).toEqual([null, null]);
    const { next, writes } = givenUp(page, files);
    caretAt(next, [1, 0]);
    paste(next, cut.dom.innerHTML);
    await arrive(files);
    expect(stored(next.doc).filter((file) => file !== null)).toEqual([fileNumber(100)]);
    expect(writes()).toBe(1);
  });

  it("arrives in a block that was deleted and brought back by undo before the document was given up", async () => {
    const { files, page } = sending();
    choose(page, 1);
    press(page, "Delete");
    expect(stored(page.doc)).toEqual([null, null]);
    act(() => {
      page.editor.commands.undo();
    });
    const { next, writes } = givenUp(page, files);
    await arrive(files);
    expect(stored(next.doc)).toEqual([null, fileNumber(100), null]);
    expect(writes()).toBe(1);
  });

  it("is given again to a new document that the server made before the file had arrived", async () => {
    const { files, page } = sending();
    const saved = Y.encodeStateAsUpdate(page.doc);
    await arrive(files);
    expect(stored(page.doc)).toEqual([null, fileNumber(100), null]);
    const { next, writes } = givenUp(page, files, saved);
    expect(stored(next.doc)).toEqual([null, fileNumber(100), null]);
    expect(writes()).toBe(1);
  });

  it("gives nothing to a document that is gone too, and stops what was on its way to it", () => {
    const { files, page } = sending();
    const { next } = givenUp(page, files);
    act(() => {
      next.editor.destroy();
      next.doc.destroy();
    });
    expect(files.pending[0]?.signal.aborted).toBe(true);
  });
});
