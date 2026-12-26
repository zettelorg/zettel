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

/** Gives the picker that is open these files, as a person who chose them. */
function chooseFiles(files: File[]): void {
  const input = picker();
  if (!input) throw new Error("No picker is open");
  Object.defineProperty(input, "files", { value: files });
  act(() => {
    input.dispatchEvent(new Event("change"));
  });
}

describe("files that are pasted before what sends them has been fetched", () => {
  it("are blocks at once where they were pasted, and each is sent into its own when it has come", async () => {
    const files = fakeFiles();
    const slow = slowParts();
    const page = openLines(["one", "two"], files.store, slow.lazy);
    caretAt(page, [0, 3]);
    // The browser is told that the paste is taken, or it would open the file.
    expect(pasteFiles(page, [png(), pdf()])).toBe(true);
    expect(slow.load).toHaveBeenCalledTimes(1);
    expect(shown(page)).toEqual(["one", "image:", "file:", "", "two"]);
    // Whoever does not wait writes on below them, as after any paste, and then elsewhere.
    typeText(page, "next");
    caretAt(page, [4, 3]);
    typeText(page, " more");
    writeAbove(page, "new");
    const typed = ["new", "one", "image:", "file:", "next", "two more"];
    expect(shown(page)).toEqual(typed);
    expect(sent(files)).toEqual([]);
    const [image, file] = [2, 3].map((at): unknown => page.editor.state.doc.child(at).attrs["id"]);
    await slow.arrive();
    // Nothing is put anywhere by then: the caret and the page are as they were left.
    expect(shown(page)).toEqual(typed);
    typeText(page, "!");
    expect(shown(page).at(-1)).toBe("two more!");
    expect(sent(files)).toEqual(["cat.png", "plan.pdf"]);
    expect([...page.record.uploads.get().keys()]).toEqual([image, file]);
    expect(screen.getByRole("progressbar", { name: "Uploading cat.png" })).toBeInTheDocument();
  });

  it("are one step, which is taken back before or after it has come", async () => {
    const files = fakeFiles();
    const slow = slowParts();
    const page = openLines(["one", "two"], files.store, slow.lazy);
    caretAt(page, [0, 3]);
    pasteFiles(page, [png(), pdf()]);
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["one", "two"]);
    pasteFiles(page, [pdf("more.pdf")]);
    await slow.arrive();
    // A block that is gone by then gets no file.
    expect(sent(files)).toEqual(["more.pdf"]);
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
      typeText(page, "x");
    }
    expect(shown(waited)).toEqual(shown(served));
    await slow.arrive();
    expect(shown(waited)).toEqual(shown(served));
    expect(shown(waited)).toEqual(["one", "image:", "file:", "x", "two"]);
    expect(sent(late)).toEqual(sent(early));
    expect(waited.record.uploads.get().size).toBe(served.record.uploads.get().size);
  });

  it("keep their blocks when it cannot be fetched, which say so, and are sent when it is asked for again", async () => {
    const files = fakeFiles();
    const slow = slowParts();
    const page = openLines(["one"], files.store, slow.lazy);
    caretAt(page, [0, 3]);
    pasteFiles(page, [png()]);
    await slow.fail();
    expect(shown(page)).toEqual(["one", "image:", ""]);
    expect(screen.getByText(UNLOADED)).toBeInTheDocument();
    expect(sent(files)).toEqual([]);
    // The next ones ask for it again, and the one that waited is sent with them.
    pasteFiles(page, [pdf()]);
    expect(slow.load).toHaveBeenCalledTimes(2);
    await slow.arrive();
    expect(shown(page)).toEqual(["one", "image:", "file:", ""]);
    expect(sent(files)).toEqual(["cat.png", "plan.pdf"]);
  });

  it("are said to be lost when their page is closed first", async () => {
    const files = fakeFiles();
    const slow = slowParts();
    const page = openLines(["one"], files.store, slow.lazy);
    const toasts = render(<Toaster />);
    pasteFiles(page, [png(), pdf()]);
    act(() => page.editor.destroy());
    await slow.arrive();
    expect(await said("2 files were not added")).toBeGreaterThan(0);
    expect(sent(files)).toEqual([]);
    toasts.unmount();
  });
});

describe("files that are dropped before what sends them has been fetched", () => {
  it("are blocks at once below the block they were dropped on, and the caret stays", async () => {
    const files = fakeFiles();
    const slow = slowParts();
    const page = openLines(["a", ">child", "b"], files.store, slow.lazy);
    caretAt(page, [2, 1]);
    expect(drop(page, [pdf()], 0, slow.lazy)).toBe(true);
    expect(slow.load).toHaveBeenCalledTimes(1);
    expect(shown(page)).toEqual(["a", ">child", "file:", "b"]);
    typeText(page, "!");
    writeAbove(page, "new");
    await slow.arrive();
    expect(shown(page)).toEqual(["new", "a", ">child", "file:", "b!"]);
    expect(sent(files)).toEqual(["plan.pdf"]);
  });

  it("go to the end of the page when the pointer was on no block", () => {
    const slow = slowParts();
    const page = openLines(["a", "b"], fakeFiles().store, slow.lazy);
    drop(page, [pdf()], 99, slow.lazy);
    expect(shown(page)).toEqual(["a", "b", "file:"]);
  });

  it("are the same page as when it was there before", () => {
    const page = openLines(["a", ">child", "b"], fakeFiles().store);
    expect(drop(page, [pdf()], 0, sharedFiles)).toBe(true);
    expect(shown(page)).toEqual(["a", ">child", "file:", "b"]);
  });
});

describe("the picker of the menu of blocks", () => {
  const open = (load: LoadFiles, files = fakeFiles()) => {
    const page = openPage([""], { ui: [{ files: files.store, loadFiles: load }] });
    caretAt(page, [0, 0]);
    return page;
  };

  it("opens within the key press that chose the entry, before what sends files has come", async () => {
    const files = fakeFiles();
    const slow = slowParts();
    const page = open(slow.load, files);
    expect(slow.load).not.toHaveBeenCalled();
    typeText(page, "/");
    // The menu begins to fetch what its entries for pictures and files need.
    expect(slow.load).toHaveBeenCalledTimes(1);
    typeText(page, "image");
    const clicked = vi.spyOn(HTMLInputElement.prototype, "click");
    press(page, "Enter");
    // Nothing was waited for: a browser opens a picker only for what a person has just done.
    expect(clicked).toHaveBeenCalledTimes(1);
    clicked.mockRestore();
    expect(picker()).toHaveAttribute("accept", "image/*");
    expect(picker()).toHaveAttribute("multiple");
    chooseFiles([png()]);
    expect(shown(page)).toEqual(["image:", ""]);
    expect(sent(files)).toEqual([]);
    await slow.arrive();
    expect(sent(files)).toEqual(["cat.png"]);
    expect(slow.load).toHaveBeenCalledTimes(1);
  });

  it("opens when nothing could be fetched, and the block of what is chosen says so", async () => {
    const slow = slowParts();
    const page = open(slow.load);
    typeText(page, "/file");
    await slow.fail();
    press(page, "Enter");
    expect(picker()).not.toBeNull();
    chooseFiles([pdf()]);
    expect(shown(page)).toEqual(["file:", ""]);
    // Whoever gave the file asked for what sends it once more.
    expect(slow.load).toHaveBeenCalledTimes(2);
    await slow.fail();
    expect(screen.getByText(UNLOADED)).toBeInTheDocument();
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
