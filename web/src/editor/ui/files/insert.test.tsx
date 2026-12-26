import { act, render, screen } from "@testing-library/react";
import { NodeSelection } from "@tiptap/pm/state";
import { beforeEach, describe, expect, it } from "vitest";

import { Toaster } from "@/ui";

import { moveUp } from "../../flat/moving";
import { caret, caretAt, closePagesAfterEach, run, shown } from "../testing";
import { dropped, pasted, type Transfer } from "./fileBlocks";
import { insertFiles, pickFiles } from "./insert";
import {
  fakeFiles,
  fileNumber,
  type FilesPage,
  openFilesPair,
  openLines,
  pdf,
  png,
  settle,
  stubPreviews,
} from "./testing";

closePagesAfterEach();
beforeEach(() => {
  stubPreviews();
});

/** What a browser hands over with a paste or a drop. jsdom has neither kind of event. */
const transfer = (files: File[], html = ""): Transfer => ({
  files,
  getData: (type) => (type === "text/html" ? html : ""),
});

/** A paste as the browser sends it. Tells whether the page took it. */
function paste({ editor }: FilesPage, files: File[], html = ""): boolean {
  const event = new Event("paste", { cancelable: true });
  Object.assign(event, { clipboardData: transfer(files, html) });
  act(() => {
    editor.view.dom.dispatchEvent(event);
  });
  return event.defaultPrevented;
}

function drop(page: FilesPage, files: File[], onto: number): boolean {
  const { editor, context } = page;
  Object.assign(document, { elementFromPoint: () => editor.view.dom.children.item(onto) });
  let taken = false;
  act(() => {
    taken = dropped(editor, context, transfer(files), { clientX: 10, clientY: 10 });
  });
  return taken;
}

const ids = ({ editor }: FilesPage): unknown[] =>
  editor.state.doc.children.map((node): unknown => node.attrs["id"]);

describe("files that are pasted", () => {
  it("become blocks below the line with the caret, with a line to go on writing in", () => {
    const files = fakeFiles();
    const page = openLines(["one", "two"], files.store);
    caretAt(page, [0, 3]);
    expect(paste(page, [png(), pdf()])).toBe(true);
    expect(shown(page)).toEqual(["one", "image:", "file:", "", "two"]);
    expect(files.pending.map(({ file }) => file.name)).toEqual(["cat.png", "plan.pdf"]);
    expect(screen.getByRole("progressbar", { name: "Uploading cat.png" })).toBeInTheDocument();
    expect(screen.getByRole("progressbar", { name: "Uploading plan.pdf" })).toBeInTheDocument();
    // The line that was there is the block it was.
    expect(ids(page)[0]).toBe("b0");
    expect(new Set(ids(page)).size).toBe(5);
  });

  it("stand above an empty line, which keeps the caret, and one undo takes them away", async () => {
    const files = fakeFiles();
    const page = openLines(["a", ""], files.store);
    caretAt(page, [1, 0]);
    paste(page, [png()]);
    expect(shown(page)).toEqual(["a", "image:", ""]);
    expect(caret(page)).toEqual([2, 0]);
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["a", ""]);
    // The file arrives for a block that is gone.
    act(() => {
      files.pending[0]?.finish();
    });
    await settle();
    expect(shown(page)).toEqual(["a", ""]);
  });

  it("each get the file that was sent for them, in whatever order the uploads end", async () => {
    const files = fakeFiles();
    const page = openLines([""], files.store);
    caretAt(page, [0, 0]);
    paste(page, [png("first.png"), png("second.png")]);
    act(() => {
      files.pending[1]?.finish();
    });
    await settle();
    act(() => {
      files.pending[0]?.finish();
    });
    await settle();
    const stored = page.editor.state.doc.children.map((node): unknown => node.attrs["fileId"]);
    expect(stored).toEqual([fileNumber(101), fileNumber(100), undefined]);
  });

  it("are left to the text when they come with text: a program that copies words sends their picture along", () => {
    const files = fakeFiles();
    const page = openLines(["a"], files.store);
    caretAt(page, [0, 1]);
    const { context, editor } = page;
    const words = transfer([png()], "<p>Some words</p><img src='x.png'>");
    expect(pasted(editor, context, words)).toBe(false);
    const ours = transfer([png()], '<div data-pm-slice="0 0 []"><img src="x.png"></div>');
    expect(pasted(editor, context, ours)).toBe(false);
    expect(pasted(editor, context, transfer([], "<p>x</p>"))).toBe(false);
    expect(pasted(editor, context, null)).toBe(false);
    expect(shown(page)).toEqual(["a"]);
    // The paste itself goes on to the text, which reads the words.
    paste(page, [png()], "<p>, and words</p>");
    expect(shown(page)).toEqual(["a, and words"]);
    expect(files.pending).toHaveLength(0);
    // A copied picture comes as a file and as HTML that is nothing but that picture.
    expect(
      paste(page, [png()], '<meta charset="utf-8"><img src="https://example.org/x.png">'),
    ).toBe(true);
    expect(shown(page)).toEqual(["a, and words", "image:", ""]);
    expect(files.pending).toHaveLength(1);
  });
});

describe("files that are dropped", () => {
  it("land below the block under the pointer and its children", () => {
    const files = fakeFiles();
    const page = openLines(["a", ">child", "b"], files.store);
    expect(drop(page, [pdf()], 0)).toBe(true);
    expect(shown(page)).toEqual(["a", ">child", "file:", "b"]);
    expect(files.pending).toHaveLength(1);
  });

  it("go to the end of the page when the pointer is on no block, and nothing is taken without files", () => {
    const page = openLines(["a", "b"], fakeFiles().store);
    expect(drop(page, [], 0)).toBe(false);
    expect(shown(page)).toEqual(["a", "b"]);
    expect(drop(page, [pdf()], 99)).toBe(true);
    expect(shown(page)).toEqual(["a", "b", "file:"]);
  });
});

describe("a page without files", () => {
  it("takes the drop, so that the browser does not open the file, and says why nothing happens", async () => {
    const page = openLines(["a"], null);
    const toasts = render(<Toaster />);
    expect(drop(page, [pdf()], 0)).toBe(true);
    expect(shown(page)).toEqual(["a"]);
    expect(await screen.findByText("Files cannot be added to this page.")).toBeInTheDocument();
    // Before the page is closed, which empties the window.
    toasts.unmount();
  });

  it("opens no picker", () => {
    const page = openLines(["a"], null);
    act(() => pickFiles(page.editor, page.context, "image"));
    expect(document.querySelector('input[type="file"]')).toBeNull();
  });
});

describe("the picker of the menu of blocks", () => {
  it("takes several files, of any kind for a file and pictures only for an image", () => {
    const page = openLines(["a"], fakeFiles().store);
    act(() => pickFiles(page.editor, page.context, "file"));
    const input = document.querySelector<HTMLInputElement>('input[type="file"]');
    expect(input?.multiple).toBe(true);
    expect(input?.accept).toBe("");
    input?.dispatchEvent(new Event("cancel"));
    expect(document.querySelector('input[type="file"]')).toBeNull();
    act(() => pickFiles(page.editor, page.context, "image"));
    expect(document.querySelector<HTMLInputElement>('input[type="file"]')?.accept).toBe("image/*");
  });
});

describe("somebody moves a block while its file is on the way", () => {
  it("and both end with the picture in the moved block", async () => {
    const files = fakeFiles();
    const { a, b, sync } = openFilesPair(["first", "second", ">child"], files.store);
    caretAt(a, [1, 6]);
    act(() => insertFiles(a.editor, a.context, [png()]));
    sync();
    expect(shown(b)).toEqual(["first", "second", ">child", "image:", ""]);
    const block: unknown = a.editor.state.doc.child(3).attrs["id"];
    // B moves the picture above the two blocks before it, which writes the picture's block anew: of
    // two runs that change places, the shorter one is written. A hears of it after the file arrived.
    act(() => {
      const { state, view } = b.editor;
      const image = state.doc.children.slice(0, 3).reduce((pos, node) => pos + node.nodeSize, 0);
      view.dispatch(state.tr.setSelection(NodeSelection.create(state.doc, image)));
    });
    run(b, moveUp);
    expect(shown(b)).toEqual(["first", "image:", "second", ">child", ""]);
    act(() => {
      files.pending[0]?.finish();
    });
    await settle();
    sync();
    await settle();
    sync();
    for (const page of [a, b]) {
      expect(shown(page)).toEqual(["first", "image:", "second", ">child", ""]);
      const moved = page.editor.state.doc.child(1);
      expect(moved.attrs).toMatchObject({ id: block, fileId: fileNumber(100) });
    }
  });
});
