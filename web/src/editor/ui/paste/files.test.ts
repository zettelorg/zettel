import { act, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { CopiedFile, FileId, PageId, StoredFile } from "@/api/types";
import { testId } from "@/test/ids";

import { sharedFiles } from "../files/lazy";
import { NOT_HERE } from "../files/pieces";
import { COPYING, UNCHECKED, UNCOPIED } from "../files/standing";
import type { FileStore } from "../files/store";
import { slowParts } from "../files/testing";
import { uploadsOf } from "../files/uploads";
import {
  caretAt,
  closePagesAfterEach,
  openPage,
  openPair,
  shown,
  typeText,
  type OpenPage,
} from "../testing";
import { attributes, openForPaste, paste } from "./testing";

closePagesAfterEach();

const stored = (id: FileId): StoredFile => ({ id, name: "cat.png", kind: "image", size_bytes: 1 });

interface CopyAsked {
  from: PageId;
  files: readonly FileId[];
  /** Answers with a copy of each of `copied`, or of every file that was asked for. */
  answer: (copied?: readonly FileId[]) => void;
  fail: () => void;
}

/** The files of a page that holds `here`. Its copies are answered when the test says so. */
function pageStore(page: PageId, here: FileId[] = []) {
  const copies: CopyAsked[] = [];
  const asked: { lists: number; list: "answers" | "fails" } = { lists: 0, list: "answers" };
  let made = 50;
  const copyOf = (from: FileId): CopiedFile => {
    const file = stored(testId("FileId", made++));
    here.push(file.id);
    return { from, file };
  };
  const store: FileStore = {
    page,
    url: (file) => `/files/${file}`,
    upload: () => Promise.reject(new Error("not in this test")),
    list: () => {
      asked.lists += 1;
      if (asked.list === "fails") return Promise.reject(new TypeError("network error"));
      return Promise.resolve(here.map(stored));
    },
    copy: (from, files) =>
      new Promise((resolve, reject) => {
        const answer = (copied = files) => resolve(copied.map(copyOf));
        copies.push({ from, files, answer, fail: () => reject(new TypeError("network error")) });
      }),
  };
  return { store, copies, asked };
}

const [pageA, pageB] = [testId("PageId", 1), testId("PageId", 2)];
const [cat, dog] = [testId("FileId", 1), testId("FileId", 3)];
const firstCopy = testId("FileId", 50);

/** What copying a picture and a file on a page with those files puts on the clipboard. */
function copied(store: FileStore | null, lazy = sharedFiles): string {
  const page = openForPaste(["image:", "file:", "text"], store, lazy);
  act(() => {
    const { state, view } = page.editor;
    const tr = state.tr.setNodeAttribute(0, "fileId", cat).setNodeAttribute(0, "alt", "A cat");
    view.dispatch(tr.setNodeAttribute(1, "fileId", dog).setNodeAttribute(1, "name", "dog.pdf"));
  });
  const { doc } = page.editor.state;
  const { dom } = page.editor.view.serializeForClipboard(doc.slice(0, 2));
  return dom.innerHTML;
}

/** A picture as another page puts it on the clipboard. */
const pictureOf = (page: PageId, file: FileId): string =>
  `<div data-type="image" data-file-id="${file}" data-from-page="${page}" data-alt="Sketch"></div>`;

const settled = () => act(async () => Promise.resolve().then(() => undefined));

/** Lets the answers of the server, and what is asked next because of them, come to an end. */
async function allSettled(): Promise<void> {
  for (let turn = 0; turn < 4; turn++) await settled();
}

const drawn = ({ editor }: OpenPage) => within(editor.view.dom);

const fileIds = (page: OpenPage): unknown[] => attributes(page, "fileId").flat();

/** Two people on the page with those files, drawn as the app draws it. */
const pair = (lines: readonly string[], store: FileStore) => openPair(lines, [{ files: store }]);

describe("blocks with files, before what copies files has been fetched", () => {
  it("are pasted at once, and their files are copied when it has come", async () => {
    const html = copied(pageStore(pageA, [cat, dog]).store);
    const { store, copies, asked } = pageStore(pageB);
    const slow = slowParts();
    const page = openPage(["", "here"], { ui: [{ files: store, loadFiles: slow.load }] });
    caretAt(page, [0, 0]);
    paste(page, html);
    expect(shown(page)).toEqual(["image:", "file:", "here"]);
    expect(fileIds(page)).toEqual([cat, dog, undefined]);
    expect(copies).toHaveLength(0);
    await slow.arrive();
    expect(copies.map(({ from, files }) => [from, files])).toEqual([[pageA, [cat, dog]]]);
    // They are first drawn as what they are: being copied, and not as files that this page is
    // asked about.
    expect(drawn(page).getAllByText(COPYING)).toHaveLength(2);
    expect(asked.lists).toBe(0);
    act(() => copies[0]?.answer());
    await allSettled();
    expect(fileIds(page)).toEqual([firstCopy, testId("FileId", 51), undefined]);
  });

  it("say on the clipboard that they are from this page", () => {
    const slow = slowParts();
    const html = copied(pageStore(pageA, [cat, dog]).store, slow.lazy);
    expect(html.match(/data-from-page="[^"]+"/gu)).toEqual([
      `data-from-page="${pageA}"`,
      `data-from-page="${pageA}"`,
    ]);
    // Copying fetches nothing by itself.
    expect(slow.lazy.here()).toBeNull();
  });

  it("are not asked about when what is pasted says nothing of pages", () => {
    const slow = slowParts();
    const page = openForPaste([""], pageStore(pageB).store, slow.lazy);
    paste(page, "<p>Words of <b>another</b> program</p>");
    expect(shown(page)).toEqual(["Words of another program"]);
    expect(slow.load).not.toHaveBeenCalled();
  });
});

describe("blocks with files, copied from page to page", () => {
  it("say on the clipboard which page they are from", () => {
    const html = copied(pageStore(pageA, [cat, dog]).store);
    expect(html.match(/data-from-page="[^"]+"/gu)).toEqual([
      `data-from-page="${pageA}"`,
      `data-from-page="${pageA}"`,
    ]);
    expect(copied(null)).not.toContain("data-from-page");
  });

  it("are on the page at once, and name the files as they are here once the server has answered", async () => {
    const html = copied(pageStore(pageA, [cat, dog]).store);
    const { store, copies } = pageStore(pageB);
    const { a, b, sync } = pair(["", "here"], store);
    caretAt(a, [0, 0]);
    paste(a, html);
    expect(shown(a)).toEqual(["image:", "file:", "here"]);
    expect(fileIds(a)).toEqual([cat, dog, undefined]);
    expect(copies.map(({ from, files }) => [from, files])).toEqual([[pageA, [cat, dog]]]);
    expect(drawn(a).getAllByText(COPYING)).toHaveLength(2);
    expect(uploadsOf(a.doc).pending()).toBe(2);
    // The other page has only one of the two.
    act(() => copies[0]?.answer([cat]));
    await allSettled();
    sync();
    await allSettled();
    expect(uploadsOf(a.doc).pending()).toBe(0);
    for (const page of [a, b]) {
      expect(shown(page)).toEqual(["image:", "file:", "here"]);
      // The one that could not be copied names what it named, and says that it is not here.
      expect(attributes(page, "fileId", "alt", "name").slice(0, 2)).toEqual([
        [firstCopy, "A cat", undefined],
        [dog, undefined, "dog.pdf"],
      ]);
      expect(drawn(page).getByRole("img", { name: "A cat" })).toBeInTheDocument();
      expect(drawn(page).getByText("dog.pdf")).toBeInTheDocument();
      expect(drawn(page).getByText(NOT_HERE)).toBeInTheDocument();
    }
  });

  it("are one step of undo, and come back with the files as they are here", async () => {
    const { store, copies } = pageStore(pageB);
    const { a, b, sync } = pair(["", "here"], store);
    caretAt(a, [0, 0]);
    paste(a, pictureOf(pageA, cat));
    act(() => copies[0]?.answer());
    await allSettled();
    expect(fileIds(a)).toEqual([firstCopy, undefined]);
    act(() => {
      a.editor.commands.undo();
    });
    await allSettled();
    expect(shown(a)).toEqual(["", "here"]);
    act(() => {
      a.editor.commands.redo();
    });
    await allSettled();
    sync();
    expect(fileIds(a)).toEqual([firstCopy, undefined]);
    expect(fileIds(b)).toEqual([firstCopy, undefined]);
    // Pasted again, the same picture asks nobody: what it is here is known.
    caretAt(a, [1, 4]);
    paste(a, pictureOf(pageA, cat));
    await allSettled();
    expect(copies).toHaveLength(1);
    // A picture that is pasted last gets a line below it, to go on writing in.
    expect(fileIds(a)).toEqual([firstCopy, undefined, firstCopy, undefined]);
  });

  it("leave alone what the person marks while the server is asked", async () => {
    const { store, copies } = pageStore(pageB);
    const long = "a long line that is typed by a person";
    const { a, b, sync } = pair(["one", "", long], store);
    caretAt(a, [1, 0]);
    paste(a, pictureOf(pageA, cat));
    expect(shown(a)).toEqual(["one", "image:", long]);
    caretAt(a, [2, 0], [2, 11]);
    const marked = a.editor.state.selection;
    act(() => copies[0]?.answer());
    await allSettled();
    sync();
    const { selection, doc } = a.editor.state;
    expect([selection.from, selection.to]).toEqual([marked.from, marked.to]);
    expect(doc.textBetween(selection.from, selection.to)).toBe("a long line");
    for (const page of [a, b]) {
      expect(shown(page)).toEqual(["one", "image:", long]);
      expect(fileIds(page)).toEqual([undefined, firstCopy, undefined]);
    }
  });

  it("leave the caret with somebody who types on", async () => {
    const { store, copies } = pageStore(pageB);
    const { a, b, sync } = pair(["one", "", "last"], store);
    caretAt(a, [1, 0]);
    paste(a, pictureOf(pageA, cat));
    caretAt(a, [2, 4]);
    typeText(a, " typed meanwhile");
    act(() => copies[0]?.answer());
    await allSettled();
    typeText(a, " and more");
    sync();
    for (const page of [a, b]) {
      expect(shown(page)).toEqual(["one", "image:", "last typed meanwhile and more"]);
      expect(fileIds(page)).toEqual([undefined, firstCopy, undefined]);
    }
  });

  it("keep their file when they are cut and pasted on their own page, though the server cannot be asked", async () => {
    const files = pageStore(pageA, [cat]);
    files.asked.list = "fails";
    const { a, b, sync } = pair(["one", "image:", "two"], files.store);
    act(() => {
      const { state, view } = a.editor;
      const at = state.doc.child(0).nodeSize;
      view.dispatch(state.tr.setNodeAttribute(at, "fileId", cat));
    });
    const { state, view } = a.editor;
    const from = state.doc.child(0).nodeSize;
    const cut = view.serializeForClipboard(state.doc.slice(from, from + 1)).dom.innerHTML;
    act(() => view.dispatch(a.editor.state.tr.delete(from, from + 1)));
    expect(shown(a)).toEqual(["one", "two"]);
    caretAt(a, [1, 3]);
    paste(a, cut);
    await allSettled();
    sync();
    for (const page of [a, b]) {
      expect(shown(page)).toEqual(["one", "two", "image:", ""]);
      expect(fileIds(page)[2]).toBe(cat);
      expect(drawn(page).queryByRole("button", { name: "Add an image" })).toBeNull();
      expect(drawn(page).getByRole("img")).toHaveAttribute("src", `/files/${cat}`);
    }
    expect(files.copies).toHaveLength(0);
  });

  it("keep naming their file, say so and offer to try again when it could not be copied", async () => {
    const { store, copies } = pageStore(pageB);
    const { a, b, sync } = pair(["", "here"], store);
    caretAt(a, [0, 0]);
    paste(a, pictureOf(pageA, cat));
    act(() => copies[0]?.fail());
    await allSettled();
    expect(fileIds(a)).toEqual([cat, undefined]);
    expect(drawn(a).getByText(UNCOPIED)).toBeInTheDocument();
    expect(drawn(a).getByText("Sketch")).toBeInTheDocument();
    expect(uploadsOf(a.doc).pending()).toBe(0);
    act(() => drawn(a).getByRole("button", { name: "Try again" }).click());
    expect(drawn(a).getByText(COPYING)).toBeInTheDocument();
    expect(copies[1]).toMatchObject({ from: pageA, files: [cat] });
    act(() => copies[1]?.answer());
    await allSettled();
    sync();
    expect(fileIds(a)).toEqual([firstCopy, undefined]);
    expect(fileIds(b)).toEqual([firstCopy, undefined]);
    expect(drawn(a).getByRole("img", { name: "Sketch" })).toBeInTheDocument();
  });

  it("say on the clipboard where a file is really from while its copy is still on the way", () => {
    const { store } = pageStore(pageB);
    const { a } = pair(["", "here"], store);
    caretAt(a, [0, 0]);
    paste(a, pictureOf(pageA, cat));
    const { doc } = a.editor.state;
    const again = a.editor.view.serializeForClipboard(doc.slice(0, 1)).dom.innerHTML;
    expect(again).toContain(`data-from-page="${pageA}"`);
  });

  it("keep the file they name when nothing says where it is from, and in a document without a server", async () => {
    const unmarked = copied(null);
    const { store, copies, asked } = pageStore(pageB, [dog]);
    const { a } = pair(["", "here"], store);
    caretAt(a, [0, 0]);
    paste(a, unmarked);
    await allSettled();
    expect(copies).toHaveLength(0);
    expect(fileIds(a).slice(0, 2)).toEqual([cat, dog]);
    // The block of the file asked which files there are, once: its file is among them.
    expect(asked.lists).toBe(1);
    expect(drawn(a).getByRole("link", { name: "Download dog.pdf" })).toBeInTheDocument();
    const alone = openForPaste(["", "here"], null);
    paste(alone, copied(pageStore(pageA, [cat, dog]).store));
    expect(fileIds(alone).slice(0, 2)).toEqual([cat, dog]);
  });
});

describe("a file that the server cannot be asked about", () => {
  it("keeps its block, which says so and asks again when told to", async () => {
    const files = pageStore(pageA, [dog]);
    files.asked.list = "fails";
    const { a } = pair(["file:", "text"], files.store);
    act(() => {
      const { state, view } = a.editor;
      view.dispatch(
        state.tr.setNodeAttribute(0, "fileId", dog).setNodeAttribute(0, "name", "dog.pdf"),
      );
    });
    await allSettled();
    expect(drawn(a).getByText("dog.pdf")).toBeInTheDocument();
    expect(drawn(a).getByText(UNCHECKED)).toBeInTheDocument();
    expect(drawn(a).queryByText(NOT_HERE)).toBeNull();
    expect(fileIds(a)[0]).toBe(dog);
    files.asked.list = "answers";
    act(() => drawn(a).getByRole("button", { name: "Try again" }).click());
    await allSettled();
    expect(drawn(a).queryByText(UNCHECKED)).toBeNull();
    expect(drawn(a).getByRole("link", { name: "Download dog.pdf" })).toBeInTheDocument();
  });

  it("is not called missing for a picture that does not load, until the server has said so", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
    const files = pageStore(pageA, []);
    files.asked.list = "fails";
    const { a } = pair(["image:", "text"], files.store);
    act(() => {
      const { state, view } = a.editor;
      view.dispatch(
        state.tr.setNodeAttribute(0, "fileId", cat).setNodeAttribute(0, "alt", "A cat"),
      );
    });
    const breakPicture = async () => {
      act(() => {
        drawn(a).getByRole("img").dispatchEvent(new Event("error"));
      });
      await allSettled();
    };
    // It is loaded again by itself a few times: the connection may be back by then.
    for (const wait of [1_000, 3_000, 10_000]) {
      await breakPicture();
      expect(drawn(a).queryByText(UNCHECKED)).toBeNull();
      expect(drawn(a).queryByText(NOT_HERE)).toBeNull();
      act(() => {
        vi.advanceTimersByTime(wait);
      });
    }
    await breakPicture();
    expect(drawn(a).getByText(UNCHECKED)).toBeInTheDocument();
    expect(drawn(a).queryByText(NOT_HERE)).toBeNull();
    files.asked.list = "answers";
    act(() => drawn(a).getByRole("button", { name: "Try again" }).click());
    // The picture is tried again, and only when it fails once more is it what the server says.
    await breakPicture();
    expect(drawn(a).getByText(NOT_HERE)).toBeInTheDocument();
    expect(fileIds(a)[0]).toBe(cat);
  });
});
