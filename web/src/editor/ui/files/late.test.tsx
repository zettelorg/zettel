import { act, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type * as Y from "yjs";

import { bodyOf } from "../../collab/body";
import { caretAt, closePagesAfterEach, openPair, shown, typeText, type OpenPage } from "../testing";
import {
  fakeFiles,
  type FakeFiles,
  fileNumber,
  filesOf,
  pasteFiles,
  png,
  settle,
  stubPreviews,
} from "./testing";
import { uploadsOf } from "./uploads";

closePagesAfterEach();

let revoked: ReturnType<typeof stubPreviews>;
beforeEach(() => {
  revoked = stubPreviews();
});

function undo({ editor }: OpenPage): void {
  act(() => {
    editor.commands.undo();
  });
}

function redo({ editor }: OpenPage): void {
  act(() => {
    editor.commands.redo();
  });
}

/** Two people on a page with the same files, drawn as the app draws it. */
const pair = (lines: readonly string[], files: FakeFiles) =>
  openPair(lines, [{ files: files.store }]);

/** Ends the upload that was begun at that place in the row, and lets the answer be written. */
async function arrive(files: FakeFiles, at = 0): Promise<void> {
  act(() => {
    files.pending[at]?.finish();
  });
  await settle();
}

/** What the document itself says the blocks name, with or without an editor on it. */
const stored = (doc: Y.Doc): unknown[] =>
  bodyOf(doc)
    .toArray()
    .map((block): unknown => ("getAttribute" in block ? block.getAttribute("fileId") : null));

describe("undo after a picture has arrived", () => {
  it("goes on step by step, takes the picture away whole, and redo brings it back with its file", async () => {
    const files = fakeFiles();
    const { a, b, sync } = pair(["", ""], files);
    caretAt(a, [0, 0]);
    typeText(a, "important text");
    caretAt(a, [1, 0]);
    expect(pasteFiles(a, [png()])).toBe(true);
    await arrive(files);
    typeText(a, "after");
    const whole = ["important text", "image:", "after"];
    expect(shown(a)).toEqual(whole);
    expect(filesOf(a)[1]).toBe(fileNumber(100));
    undo(a);
    expect(shown(a)).toEqual(["important text", "image:", ""]);
    // The file is no step: what is undone next is the picture, block and all.
    expect(filesOf(a)[1]).toBe(fileNumber(100));
    undo(a);
    await settle();
    expect(shown(a)).toEqual(["important text", ""]);
    undo(a);
    expect(shown(a)).toEqual(["", ""]);
    for (let more = 0; more < 3; more++) undo(a);
    await settle();
    expect(shown(a)).toEqual(["", ""]);
    for (let back = 0; back < 3; back++) redo(a);
    await settle();
    sync();
    for (const page of [a, b]) {
      expect(shown(page)).toEqual(whole);
      expect(filesOf(page)[1]).toBe(fileNumber(100));
    }
  });

  it("works while somebody else writes, and never puts back what was undone", async () => {
    const files = fakeFiles();
    const { a, b, sync } = pair(["one", ""], files);
    caretAt(a, [1, 0]);
    pasteFiles(a, [png()]);
    typeText(a, "hello");
    await arrive(files);
    sync();
    expect(shown(b)).toEqual(["one", "image:", "hello"]);
    caretAt(b, [0, 3], [0, 3], { focus: false });
    for (const expected of [
      ["one!", "image:", ""],
      ["one!!", ""],
      ["one!!!", ""],
    ]) {
      undo(a);
      typeText(b, "!");
      sync();
      await settle();
      sync();
      expect(shown(a)).toEqual(expected);
      expect(shown(b)).toEqual(expected);
    }
  });

  it("gives a block its file when the file came while the block was undone", async () => {
    const files = fakeFiles();
    const { a, b, sync } = pair(["a", ""], files);
    caretAt(a, [1, 0]);
    pasteFiles(a, [png()]);
    undo(a);
    expect(shown(a)).toEqual(["a", ""]);
    await arrive(files);
    expect(shown(a)).toEqual(["a", ""]);
    redo(a);
    await settle();
    sync();
    expect(filesOf(a)).toEqual([null, fileNumber(100), null]);
    expect(filesOf(b)).toEqual([null, fileNumber(100), null]);
    // Putting the file there was no step either: one undo takes the block away again.
    undo(a);
    await settle();
    expect(shown(a)).toEqual(["a", ""]);
  });
});

describe("an upload belongs to the document", () => {
  it("and sets the file in it when it ends after its editor was closed", async () => {
    const files = fakeFiles();
    const { a, b, sync } = pair(["one", ""], files);
    caretAt(a, [1, 0]);
    pasteFiles(a, [png()]);
    sync();
    expect(filesOf(b)).toEqual([null, null, null]);
    act(() => a.editor.destroy());
    expect(files.pending[0]?.signal.aborted).toBe(false);
    await arrive(files);
    sync();
    expect(stored(a.doc)[1]).toBe(fileNumber(100));
    expect(filesOf(b)).toEqual([null, fileNumber(100), null]);
    const picture = within(b.editor.view.dom).getByRole("img");
    expect(picture).toHaveAttribute("src", `/files/${fileNumber(100)}?disposition=inline`);
  });

  it("tells whoever holds the document how many files are on their way", async () => {
    const files = fakeFiles();
    const { a } = pair(["one", ""], files);
    const uploads = uploadsOf(a.doc);
    const heard = vi.fn();
    const stop = uploads.subscribe(heard);
    expect(uploads.pending()).toBe(0);
    caretAt(a, [1, 0]);
    pasteFiles(a, [png("first.png"), png("second.png")]);
    expect(uploads.pending()).toBe(2);
    expect(heard).toHaveBeenCalled();
    await arrive(files);
    expect(uploads.pending()).toBe(1);
    // One that failed is not on its way: its block says so, and waits for the person.
    act(() => files.pending[1]?.fail(new TypeError("network error")));
    await settle();
    expect(uploads.pending()).toBe(0);
    const calls = heard.mock.calls.length;
    stop();
    pasteFiles(a, [png()]);
    expect(uploads.pending()).toBe(1);
    expect(heard).toHaveBeenCalledTimes(calls);
  });

  it("is stopped, and gives its picture back, when the document goes", async () => {
    const files = fakeFiles();
    const { a } = pair(["one", ""], files);
    caretAt(a, [1, 0]);
    pasteFiles(a, [png()]);
    expect(revoked).not.toHaveBeenCalled();
    act(() => {
      a.editor.destroy();
      a.doc.destroy();
    });
    await settle();
    expect(files.pending[0]?.signal.aborted).toBe(true);
    expect(revoked).toHaveBeenCalledWith("blob:preview-0");
    expect(uploadsOf(a.doc).pending()).toBe(0);
  });
});

describe("the picture the browser holds for an upload", () => {
  it("is given back when the upload fails, and made anew when it is tried again", async () => {
    const files = fakeFiles();
    const { a } = pair(["one", ""], files);
    caretAt(a, [1, 0]);
    pasteFiles(a, [png()]);
    const page = within(a.editor.view.dom);
    expect(page.getByRole("img")).toHaveAttribute("src", "blob:preview-0");
    act(() => files.pending[0]?.fail(new TypeError("network error")));
    await settle();
    expect(revoked).toHaveBeenCalledWith("blob:preview-0");
    expect(page.queryByRole("img")).toBeNull();
    act(() => page.getByRole("button", { name: "Try again" }).click());
    expect(page.getByRole("img")).toHaveAttribute("src", "blob:preview-1");
    await arrive(files, 1);
    expect(revoked).toHaveBeenCalledWith("blob:preview-1");
    expect(filesOf(a)[1]).toBe(fileNumber(100));
  });
});
