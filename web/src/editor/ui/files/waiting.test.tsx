import { act, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { Toaster } from "@/ui";

import { paste, pastePlain } from "../paste/testing";
import {
  caretAt,
  closePagesAfterEach,
  openPage,
  type OpenPage,
  press,
  shown,
  typeText,
} from "../testing";
import { dropped, type Transfer } from "./fileBlocks";
import { type LazyFiles, type LoadFiles, sharedFiles } from "./lazy";
import { UNLOADED } from "./room";
import {
  fakeFiles,
  type FilesPage,
  openLines,
  pasteFiles,
  pdf,
  png,
  slowParts,
  stubPreviews,
} from "./testing";

closePagesAfterEach();
beforeEach(() => {
  stubPreviews();
});

const transfer = (files: File[]): Transfer => ({ files, getData: () => "" });

function drop(page: FilesPage, files: File[], onto: number, lazy: LazyFiles): boolean {
  const { editor, context } = page;
  Object.assign(document, { elementFromPoint: () => editor.view.dom.children.item(onto) });
  let taken = false;
  act(() => {
    taken = dropped(editor, context, transfer(files), { clientX: 10, clientY: 10 }, lazy);
  });
  return taken;
}

/** Writes a line at the top of the page, as somebody else does meanwhile. */
function writeAbove({ editor }: OpenPage, text: string): void {
  act(() => {
    const { state, view } = editor;
    const above = state.schema.node("textBlock", { id: "above" }, state.schema.text(text));
    view.dispatch(state.tr.insert(0, above));
  });
}

const sent = (files: ReturnType<typeof fakeFiles>): string[] =>
  files.pending.map(({ file }) => file.name);

const picker = () => document.querySelector<HTMLInputElement>('input[type="file"]');

/** How often the window's edge says something. What interrupts is there to be seen and to be read out. */
const said = async (words: string): Promise<number> => (await screen.findAllByText(words)).length;

describe("files that are pasted before what makes their blocks has been fetched", () => {
  it("are taken at once, and become blocks at the caret as it is when it has come", async () => {
    const files = fakeFiles();
    const slow = slowParts();
    const page = openLines(["one", "two"], files.store, slow.lazy);
    caretAt(page, [0, 3]);
    // The browser is told that the paste is taken, or it would open the file.
    expect(pasteFiles(page, [png(), pdf()])).toBe(true);
    expect(slow.load).toHaveBeenCalledTimes(1);
    expect(shown(page)).toEqual(["one", "two"]);
    caretAt(page, [1, 3]);
    await slow.arrive();
    expect(shown(page)).toEqual(["one", "two", "image:", "file:", ""]);
    expect(sent(files)).toEqual(["cat.png", "plan.pdf"]);
    expect(screen.getByRole("progressbar", { name: "Uploading cat.png" })).toBeInTheDocument();
    // They were put on the page as one step.
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["one", "two"]);
  });

  it("end as the same page and the same uploads as when it was there before", async () => {
    const [late, early] = [fakeFiles(), fakeFiles()];
    const slow = slowParts();
    const waited = openLines(["one", "two"], late.store, slow.lazy);
    const served = openLines(["one", "two"], early.store);
    for (const page of [waited, served]) {
      caretAt(page, [0, 3]);
      pasteFiles(page, [png(), pdf()]);
    }
    await slow.arrive();
    expect(shown(waited)).toEqual(shown(served));
    expect(shown(waited)).toEqual(["one", "image:", "file:", "", "two"]);
    expect(sent(late)).toEqual(sent(early));
    expect(waited.record.uploads.get().size).toBe(served.record.uploads.get().size);
  });

  it("are not lost silently when it cannot be fetched", async () => {
    const files = fakeFiles();
    const slow = slowParts();
    const page = openLines(["one"], files.store, slow.lazy);
    const toasts = render(<Toaster />);
    caretAt(page, [0, 3]);
    pasteFiles(page, [png()]);
    await slow.fail();
    expect(await said("cat.png was not added")).toBeGreaterThan(0);
    expect(screen.getAllByText(`${UNLOADED}.`).length).toBeGreaterThan(0);
    expect(shown(page)).toEqual(["one"]);
    // The next ones ask for it again, and do not bring the lost one back.
    pasteFiles(page, [pdf(), pdf("more.pdf")]);
    expect(slow.load).toHaveBeenCalledTimes(2);
    await slow.arrive();
    expect(shown(page)).toEqual(["one", "file:", "file:", ""]);
    expect(sent(files)).toEqual(["plan.pdf", "more.pdf"]);
    toasts.unmount();
  });

  it("are said to be lost when their page is closed first", async () => {
    const slow = slowParts();
    const page = openLines(["one"], fakeFiles().store, slow.lazy);
    const toasts = render(<Toaster />);
    pasteFiles(page, [png(), pdf()]);
    act(() => page.editor.destroy());
    await slow.arrive();
    expect(await said("2 files were not added")).toBeGreaterThan(0);
    toasts.unmount();
  });
});

describe("files that are dropped before what makes their blocks has been fetched", () => {
  it("land below the block they were dropped on, wherever it is when it has come", async () => {
    const files = fakeFiles();
    const slow = slowParts();
    const page = openLines(["a", ">child", "b"], files.store, slow.lazy);
    expect(drop(page, [pdf()], 0, slow.lazy)).toBe(true);
    expect(slow.load).toHaveBeenCalledTimes(1);
    expect(shown(page)).toEqual(["a", ">child", "b"]);
    writeAbove(page, "new");
    await slow.arrive();
    expect(shown(page)).toEqual(["new", "a", ">child", "file:", "b"]);
    expect(sent(files)).toEqual(["plan.pdf"]);
  });

  it("go to the end of the page as it is then when the pointer was on no block, or the block is gone", async () => {
    const slow = slowParts();
    const page = openLines(["a", "b"], fakeFiles().store, slow.lazy);
    drop(page, [pdf()], 99, slow.lazy);
    drop(page, [png()], 0, slow.lazy);
    act(() => {
      const { state, view } = page.editor;
      view.dispatch(state.tr.delete(0, state.doc.child(0).nodeSize));
    });
    await slow.arrive();
    expect(shown(page)).toEqual(["b", "file:", "image:"]);
  });

  it("are the same page as when it was there before", () => {
    const page = openLines(["a", ">child", "b"], fakeFiles().store);
    expect(drop(page, [pdf()], 0, sharedFiles)).toBe(true);
    expect(shown(page)).toEqual(["a", ">child", "file:", "b"]);
  });
});

describe("the picker of the menu of blocks", () => {
  const open = (load: LoadFiles) => {
    const page = openPage([""], { ui: [{ files: fakeFiles().store, loadFiles: load }] });
    caretAt(page, [0, 0]);
    return page;
  };

  it("is fetched when the menu opens with its entries, and opens when it has come", async () => {
    const slow = slowParts();
    const page = open(slow.load);
    expect(slow.load).not.toHaveBeenCalled();
    typeText(page, "/");
    expect(slow.load).toHaveBeenCalledTimes(1);
    typeText(page, "image");
    press(page, "Enter");
    expect(picker()).toBeNull();
    await slow.arrive();
    expect(picker()).toHaveAttribute("accept", "image/*");
    expect(slow.load).toHaveBeenCalledTimes(1);
  });

  it("opens within the key press that chose the entry when it is there by then", async () => {
    const slow = slowParts();
    const page = open(slow.load);
    typeText(page, "/");
    await slow.arrive();
    typeText(page, "file");
    const clicked = vi.spyOn(HTMLInputElement.prototype, "click");
    press(page, "Enter");
    // Nothing was waited for: a browser opens a picker only for what a person has just done.
    expect(clicked).toHaveBeenCalledTimes(1);
    expect(picker()).toHaveAttribute("multiple");
    clicked.mockRestore();
  });

  it("says that nothing opens when it cannot be fetched", async () => {
    const slow = slowParts();
    const page = open(slow.load);
    const toasts = render(<Toaster />);
    typeText(page, "/image");
    press(page, "Enter");
    await slow.fail();
    expect(await said(UNLOADED)).toBeGreaterThan(0);
    expect(picker()).toBeNull();
    toasts.unmount();
  });

  it("is not fetched by a menu that does not offer it: a page without files, or a table cell", () => {
    const load = vi.fn<LoadFiles>(() => Promise.reject(new Error("Nothing asks for this")));
    const page = openPage([""], { ui: [{ loadFiles: load }] });
    caretAt(page, [0, 0]);
    typeText(page, "/");
    expect(screen.getByRole("listbox", { name: "Blocks" })).toBeInTheDocument();
    expect(load).not.toHaveBeenCalled();
  });
});

describe("a page without pictures and files", () => {
  it("never fetches what draws them, whatever is typed, pasted or dropped that is no file", () => {
    const load: LoadFiles = () => {
      throw new Error("A page without pictures and files fetched what draws them");
    };
    const called = vi.fn(load);
    const files = fakeFiles();
    const page = openPage(["some text", "codeBlock:x = 1", "divider:"], {
      ui: [{ files: files.store, loadFiles: called }],
    });
    caretAt(page, [0, 4]);
    typeText(page, " more");
    paste(page, "<h1>A title</h1><p>Some <b>words</b></p><ul><li>one</li></ul>");
    pastePlain(page, "plain words");
    // A program that copies words sends their picture along: the words are what is meant.
    pasteFiles(page, [png()], "<p>, and their picture</p>");
    const text = shown(page).join("\n");
    expect(text).toContain("A title");
    expect(text).toContain("plain words, and their picture");
    expect(text).not.toContain("image:");
    expect(called).not.toHaveBeenCalled();
    expect(files.pending).toHaveLength(0);
  });
});
