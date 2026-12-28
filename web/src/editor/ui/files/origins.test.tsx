import { act, screen, within } from "@testing-library/react";
import { Fragment, Slice } from "@tiptap/pm/model";
import { beforeEach, describe, expect, it } from "vitest";
import * as Y from "yjs";

import { bodyOf } from "../../collab/body";
import { readBlocks } from "../../flat/model";
import { followCopied } from "../paste/files";
import { paste } from "../paste/testing";
import { caretAt, closePagesAfterEach, openPair, press, shown, type OpenPage } from "../testing";
import {
  attachment,
  fakeFiles,
  type FakeFiles,
  fileNumber,
  filesOf,
  openFiles,
  pageOf,
  pasteFiles,
  pdf,
  settle,
  stubPreviews,
} from "./testing";
import { upload } from "./uploads";
import type { BlockId } from "@/api/types";

import { madeId } from "../../schema/ids";

closePagesAfterEach();
beforeEach(() => {
  stubPreviews();
});

const pair = (lines: readonly string[], files: FakeFiles) =>
  openPair(lines, [{ files: files.store }]);

const drawn = ({ editor }: OpenPage) => within(editor.view.dom);

const bars = (page: OpenPage): HTMLElement[] => drawn(page).queryAllByRole("progressbar");

const empty = (page: OpenPage): HTMLElement[] =>
  drawn(page).queryAllByRole("button", { name: "Add a file" });

const idAt = ({ editor }: OpenPage, index: number): BlockId =>
  madeId(String(editor.state.doc.child(index).attrs["id"]));

/** What the document itself says the blocks name, with or without an editor on it. */
const stored = (doc: Y.Doc): unknown[] =>
  bodyOf(doc)
    .toArray()
    .map((block): unknown => ("getAttribute" in block ? block.getAttribute("fileId") : null));

/** The lines, and a file that has just been pasted into the last, empty one and is on its way. */
function sending(lines: readonly string[]) {
  const files = fakeFiles();
  const both = pair([...lines, ""], files);
  caretAt(both.a, [lines.length, 0]);
  pasteFiles(both.a, [pdf()]);
  return { files, ...both, at: lines.length };
}

describe("the blocks that wait for one upload", () => {
  it("are each their own again when the upload is given up", async () => {
    const { files, a, at } = sending(["one"]);
    act(() => {
      a.editor.commands.setNodeSelection(readBlocks(a.editor.state.doc)[at]?.pos ?? 0);
    });
    press(a, "Mod-d");
    expect(bars(a)).toHaveLength(2);
    act(() => drawn(a).getAllByRole("button", { name: "Cancel" })[0]?.click());
    await settle();
    expect(files.pending[0]?.signal.aborted).toBe(true);
    expect(empty(a)).toHaveLength(2);
    // A file that is chosen for the copy now is the copy's alone.
    act(() => upload(a.doc, files.store, idAt(a, at + 1), pdf("other.pdf")));
    expect(bars(a)).toHaveLength(1);
    expect(empty(a)).toHaveLength(1);
    act(() => {
      files.pending[1]?.finish();
    });
    await settle();
    expect(filesOf(a).slice(at, at + 2)).toEqual([null, fileNumber(100)]);
  });

  it("are not joined by a new block below that is no copy", () => {
    const { a, at } = sending(["one"]);
    act(() => {
      const { state, view } = a.editor;
      const below = readBlocks(state.doc)[at]?.end ?? 0;
      view.dispatch(state.tr.insert(below, state.schema.node("image")));
    });
    expect(shown(a).slice(at, at + 2)).toEqual(["file:", "image:"]);
    expect(bars(a)).toHaveLength(1);
    expect(drawn(a).getByRole("button", { name: "Add an image" })).toBeInTheDocument();
  });

  it("are not joined by a block without an id that somebody else put below", () => {
    const { a, b, sync, at } = sending(["one"]);
    sync();
    act(() => bodyOf(b.doc).insert(at + 1, [new Y.XmlElement("file")]));
    sync();
    expect(shown(a).slice(at, at + 2)).toEqual(["file:", "file:"]);
    expect(bars(a)).toHaveLength(1);
    expect(empty(a)).toHaveLength(1);
  });

  it("are not joined by a pasted block that was copied from another one", () => {
    const { a, at } = sending(["file:", "one"]);
    const { doc } = a.editor.state;
    const other = a.editor.view.serializeForClipboard(doc.slice(0, doc.child(0).nodeSize));
    // Into the line below the upload: the pasted block stands where a duplicate would stand.
    caretAt(a, [at + 1, 0]);
    paste(a, other.dom.innerHTML);
    // The pasted block took the place of the line, and gets one below it to go on writing in.
    expect(shown(a)).toEqual(["file:", "one", "file:", "file:", ""]);
    expect(bars(a)).toHaveLength(1);
    expect(empty(a)).toHaveLength(2);
  });

  it("are left alone by a paste whose blocks cannot be told apart by their order", () => {
    const files = fakeFiles();
    const page = openFiles(pageOf(attachment()), files.store);
    act(() => upload(page.doc, files.store, madeId("att"), pdf()));
    const slice = new Slice(Fragment.from(page.editor.schema.node("file")), 0, 0);
    expect(followCopied(page.record, slice, [madeId("att"), madeId("other")])).toBe(slice);
    const followed = followCopied(page.record, slice, [madeId("att")]);
    expect(followed.content.firstChild?.attrs["id"]).toEqual(expect.any(String));
  });

  it("include a copy that a merge has left of the block", async () => {
    const files = fakeFiles();
    const page = openFiles(pageOf(attachment(), attachment({ id: "att.200-3" })), files.store);
    act(() => upload(page.doc, files.store, madeId("att"), pdf()));
    expect(screen.getAllByRole("progressbar")).toHaveLength(2);
    act(() => {
      files.pending[0]?.finish();
    });
    await settle();
    expect(filesOf(page)).toEqual([fileNumber(100), fileNumber(100)]);
  });
});

describe("an upload that another one replaces", () => {
  it("is stopped and ends unseen: the block shows the new one, and gets its file", async () => {
    const files = fakeFiles();
    const page = openFiles(pageOf(attachment()), files.store);
    act(() => upload(page.doc, files.store, madeId("att"), pdf("first.pdf")));
    act(() => upload(page.doc, files.store, madeId("att"), pdf("second.pdf")));
    expect(files.pending[0]?.signal.aborted).toBe(true);
    await settle();
    expect(screen.getByRole("progressbar", { name: "Uploading second.pdf" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
    act(() => {
      files.pending[1]?.finish();
    });
    await settle();
    expect(filesOf(page)).toEqual([fileNumber(100)]);
  });
});

describe("a document that is gone", () => {
  it("is sent no file", () => {
    const files = fakeFiles();
    const page = openFiles(pageOf(attachment()), files.store);
    act(() => {
      page.editor.destroy();
      page.doc.destroy();
    });
    upload(page.doc, files.store, madeId("att"), pdf());
    expect(files.pending).toHaveLength(0);
  });

  it("is not written to when a block that is owed a file comes back at that moment", async () => {
    const { files, a, at } = sending(["one"]);
    act(() => {
      a.editor.commands.undo();
    });
    act(() => {
      files.pending[0]?.finish();
    });
    await settle();
    expect(shown(a)).toEqual(["one", ""]);
    act(() => {
      a.editor.commands.redo();
      a.editor.destroy();
      a.doc.destroy();
    });
    await settle();
    expect(stored(a.doc)[at]).toBeUndefined();
  });
});
