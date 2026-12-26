import { act, within } from "@testing-library/react";
import { NodeSelection } from "@tiptap/pm/state";
import { beforeEach, describe, expect, it } from "vitest";

import { readBlocks } from "../../flat/model";
import { paste } from "../paste/testing";
import { caretAt, closePagesAfterEach, openPair, press, shown, type OpenPage } from "../testing";
import {
  fakeFiles,
  type FakeFiles,
  fileNumber,
  filesOf,
  pasteFiles,
  pdf,
  settle,
  stubPreviews,
} from "./testing";

closePagesAfterEach();
beforeEach(() => {
  stubPreviews();
});

/** Two people on a page with the same files, drawn as the app draws it. */
const pair = (lines: readonly string[], files: FakeFiles) =>
  openPair(lines, [{ files: files.store }]);

const drawn = ({ editor }: OpenPage) => within(editor.view.dom);

/** How far each block that shows an upload says it is. */
const progress = (page: OpenPage): (string | null)[] =>
  drawn(page)
    .queryAllByRole("progressbar")
    .map((bar) => bar.getAttribute("aria-valuenow"));

/** Chooses the block at that place, as a click on it does. */
function choose({ editor }: OpenPage, index: number): void {
  act(() => {
    const { state, view } = editor;
    const pos = readBlocks(state.doc)[index]?.pos ?? 0;
    view.dispatch(state.tr.setSelection(NodeSelection.create(state.doc, pos)));
    view.focus();
  });
}

/** Cuts the chosen block as the browser does, and gives what the clipboard holds then. */
function cut({ editor }: OpenPage): string {
  const { state, view } = editor;
  const html = view.serializeForClipboard(state.selection.content()).dom.innerHTML;
  act(() => view.dispatch(state.tr.deleteSelection().setMeta("uiEvent", "cut")));
  return html;
}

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

/** A page on which a file has just been pasted into the empty line, and is on its way. */
function sending() {
  const files = fakeFiles();
  const both = pair(["one", "", "two"], files);
  caretAt(both.a, [1, 0]);
  pasteFiles(both.a, [pdf()]);
  expect(shown(both.a)).toEqual(["one", "file:", "", "two"]);
  return { files, ...both };
}

/** Ends the upload, and lets the answer be written and sent to the other person. */
async function arrive(files: FakeFiles, sync: () => void): Promise<void> {
  act(() => {
    files.pending[0]?.finish();
  });
  await settle();
  sync();
  await settle();
}

const file = fileNumber(100);

describe("a block that is cut and pasted while its file is on the way", () => {
  it("shows how far the file is where it is now, and gets it when it has arrived", async () => {
    const { files, a, b, sync } = sending();
    choose(a, 1);
    const clipboard = cut(a);
    expect(shown(a)).toEqual(["one", "", "two"]);
    expect(files.pending[0]?.signal.aborted).toBe(false);
    caretAt(a, [1, 0]);
    paste(a, clipboard);
    expect(shown(a)).toEqual(["one", "file:", "two"]);
    act(() => files.pending[0]?.progress(4));
    expect(progress(a)).toEqual(["50"]);
    await arrive(files, sync);
    for (const page of [a, b]) {
      expect(filesOf(page)).toEqual([null, file, null]);
      expect(drawn(page).getByRole("link", { name: "Download plan.pdf" })).toBeInTheDocument();
    }
  });

  it("gets the file that arrived while it was on the clipboard", async () => {
    const { files, a, b, sync } = sending();
    choose(a, 1);
    const clipboard = cut(a);
    await arrive(files, sync);
    caretAt(a, [1, 0]);
    paste(a, clipboard);
    await settle();
    sync();
    expect(filesOf(a)).toEqual([null, file, null]);
    expect(filesOf(b)).toEqual([null, file, null]);
  });

  it("is brought back by redo after an undo, and gets its file all the same", async () => {
    const { files, a, b, sync } = sending();
    choose(a, 1);
    const clipboard = cut(a);
    caretAt(a, [1, 0]);
    paste(a, clipboard);
    const pasted = ["one", "file:", "two"];
    expect(shown(a)).toEqual(pasted);
    undo(a);
    expect(shown(a)).not.toEqual(pasted);
    redo(a);
    expect(shown(a)).toEqual(pasted);
    expect(progress(a)).toEqual(["0"]);
    await arrive(files, sync);
    expect(filesOf(a)).toEqual([null, file, null]);
    expect(filesOf(b)).toEqual([null, file, null]);
  });
});

describe("a block that is duplicated while its file is on the way", () => {
  it("and its copy both show how far the file is, and both get it", async () => {
    const { files, a, b, sync } = sending();
    choose(a, 1);
    expect(press(a, "Mod-d")).toBe(true);
    expect(shown(a)).toEqual(["one", "file:", "file:", "", "two"]);
    act(() => files.pending[0]?.progress(2));
    expect(progress(a)).toEqual(["25", "25"]);
    expect(files.pending).toHaveLength(1);
    await arrive(files, sync);
    for (const page of [a, b]) {
      expect(filesOf(page)).toEqual([null, file, file, null, null]);
      expect(drawn(page).getAllByRole("link", { name: "Download plan.pdf" })).toHaveLength(2);
    }
  });

  it("has a copy that undo takes away and redo brings back, with the file for both", async () => {
    const { files, a, b, sync } = sending();
    choose(a, 1);
    press(a, "Mod-d");
    undo(a);
    expect(shown(a)).toEqual(["one", "file:", "", "two"]);
    redo(a);
    expect(progress(a)).toEqual(["0", "0"]);
    await arrive(files, sync);
    expect(filesOf(a)).toEqual([null, file, file, null, null]);
    expect(filesOf(b)).toEqual([null, file, file, null, null]);
  });
});

describe("a block that is deleted while its file is on the way", () => {
  it("comes back by undo with its progress, goes again by redo, and gets the file when it is there", async () => {
    const { files, a, b, sync } = sending();
    choose(a, 1);
    press(a, "Backspace");
    expect(shown(a)).toEqual(["one", "", "two"]);
    undo(a);
    expect(progress(a)).toEqual(["0"]);
    redo(a);
    expect(shown(a)).toEqual(["one", "", "two"]);
    undo(a);
    await arrive(files, sync);
    expect(filesOf(a)).toEqual([null, file, null, null]);
    expect(filesOf(b)).toEqual([null, file, null, null]);
  });
});
