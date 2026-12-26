import { act } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { CopiedFile, FileId, PageId, StoredFile } from "@/api/types";
import { testId } from "@/test/ids";

import type { FileStore } from "../files/store";
import { caretAt, closePagesAfterEach, openPair, shown, typeText, type OpenPage } from "../testing";
import { gdocs } from "./fixtures/gdocs";
import { pastePlugin } from "./paste";
import { attributes, linkOn, openForPaste, paste, pastePlain, runs } from "./testing";

closePagesAfterEach();

describe("plain text", () => {
  it("is a paragraph for each line, and Markdown stays the text it is", () => {
    const page = openForPaste();
    pastePlain(page, "# Title\n- item\n\n1. first\n> quoted\n[ ] box\n```\ncode\n```");
    expect(shown(page)).toEqual([
      "# Title",
      "- item",
      "1. first",
      "> quoted",
      "[ ] box",
      "```",
      "code",
      "```",
    ]);
  });

  it("keeps its lines in a code block", () => {
    const page = openForPaste(["codeBlock:"]);
    pastePlain(page, "a\n  b\n\nc");
    expect(shown(page)).toEqual(["codeBlock:a\n  b\n\nc"]);
  });
});

describe("an address that is pasted alone", () => {
  it("is a link where the caret is, and one undo takes it away", () => {
    const page = openForPaste(["see "]);
    caretAt(page, [0, 4]);
    pastePlain(page, "https://example.org/a");
    expect(runs(page, 0)).toEqual(["see ", "https://example.org/a:link"]);
    expect(linkOn(page, "https://example.org/a")).toBe("https://example.org/a");
    typeText(page, " and");
    expect(runs(page, 0).at(-1)).toBe(" and");
    act(() => {
      page.editor.commands.undo();
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["see "]);
  });

  it("gets its scheme, and keeps the words that were pasted", () => {
    const page = openForPaste();
    pastePlain(page, "www.example.org");
    expect(linkOn(page, "www.example.org")).toBe("https://www.example.org");
    const mail = openForPaste();
    pastePlain(mail, "ana@example.org");
    expect(linkOn(mail, "ana@example.org")).toBe("mailto:ana@example.org");
  });

  it("goes on the words that are marked, which stay the words they were", () => {
    const { a, b, sync } = openPair(["read the manual now"]);
    act(() => {
      a.editor.registerPlugin(pastePlugin(a.editor, null));
    });
    caretAt(a, [0, 5], [0, 15]);
    // Somebody else writes in the marked words at that moment.
    caretAt(b, [0, 8], [0, 8], { focus: false });
    typeText(b, " fine");
    pastePlain(a, "https://example.org/manual");
    sync();
    for (const page of [a, b] satisfies OpenPage[]) {
      expect(shown(page)).toEqual(["read the fine manual now"]);
      expect(runs(page, 0).at(0)).toBe("read ");
      expect(runs(page, 0).at(-1)).toBe(" now");
    }
    // What the other person wrote may or may not be part of the link; the marked words are.
    const linked = runs(a, 0)
      .filter((run) => run.endsWith(":link"))
      .join("");
    expect(linked).toContain("the");
    expect(linked).toContain("manual");
    expect(runs(b, 0)).toEqual(runs(a, 0));
  });

  it("is text in code, and among other words", () => {
    const code = openForPaste(["codeBlock:"]);
    pastePlain(code, "https://example.org");
    expect(shown(code)).toEqual(["codeBlock:https://example.org"]);
    expect(code.editor.state.doc.firstChild?.firstChild?.marks).toEqual([]);
    const page = openForPaste();
    pastePlain(page, "go to https://example.org now");
    expect(runs(page, 0)).toEqual(["go to https://example.org now"]);
    const name = openForPaste();
    pastePlain(name, "notes.txt");
    expect(runs(name, 0)).toEqual(["notes.txt"]);
  });
});

describe("the ids of pasted blocks", () => {
  it("are new ones, whatever the HTML says", () => {
    const page = openForPaste(["a", "b"]);
    caretAt(page, [1, 1]);
    paste(
      page,
      '<div data-kind="paragraph" data-id="b0">x</div><div data-kind="todo" data-id="b0">y</div><p id="b1" data-id="b1">z</p>',
    );
    const ids = attributes(page, "id").flat();
    expect(shown(page)).toEqual(["a", "bx", "todo:y", "z"]);
    expect(new Set(ids).size).toBe(ids.length);
    expect(ids.every((id) => typeof id === "string" && id !== "")).toBe(true);
    expect(ids.filter((id) => id === "b0")).toHaveLength(1);
    expect(ids.filter((id) => id === "b1")).toHaveLength(1);
  });
});

interface Asked {
  lists: number;
  copies: [PageId, readonly FileId[]][];
}

const stored = (id: FileId): StoredFile => ({ id, name: "cat.png", kind: "image", size_bytes: 1 });

/** The files of a page that holds `here`, and gets a copy of each file in `copies` when asked. */
function fakeFiles(page: PageId, here: FileId[], copies: Map<FileId, FileId> | "refuses") {
  const asked: Asked = { lists: 0, copies: [] };
  const store: FileStore = {
    page,
    url: (file) => `/files/${file}`,
    upload: () => Promise.reject(new Error("not in this test")),
    list: () => {
      asked.lists += 1;
      return Promise.resolve(here.map(stored));
    },
    copy: (from, files) => {
      asked.copies.push([from, files]);
      if (copies === "refuses") return Promise.reject(new Error("not found"));
      const made: CopiedFile[] = files.flatMap((file) => {
        const copy = copies.get(file);
        return copy ? [{ from: file, file: stored(copy) }] : [];
      });
      return Promise.resolve(made);
    },
  };
  return { store, asked };
}

const [pageA, pageB] = [testId("PageId", 1), testId("PageId", 2)];
const [cat, catHere, dog] = [testId("FileId", 1), testId("FileId", 2), testId("FileId", 3)];

/** What copying a picture and a file on a page with those files puts on the clipboard. */
function copied(store: FileStore | null): string {
  const page = openForPaste(["image:", "file:", "text"], store);
  act(() => {
    const { state, view } = page.editor;
    const tr = state.tr.setNodeAttribute(0, "fileId", cat).setNodeAttribute(0, "alt", "A cat");
    view.dispatch(tr.setNodeAttribute(1, "fileId", dog).setNodeAttribute(1, "name", "dog.pdf"));
  });
  const { doc } = page.editor.state;
  const { dom } = page.editor.view.serializeForClipboard(doc.slice(0, 2));
  return dom.innerHTML;
}

const settled = () => act(async () => Promise.resolve());

describe("blocks with files, copied from page to page", () => {
  it("say on the clipboard which page they are from", () => {
    const html = copied(fakeFiles(pageA, [cat, dog], new Map()).store);
    expect(html.match(/data-from-page="[^"]+"/gu)).toEqual([
      `data-from-page="${pageA}"`,
      `data-from-page="${pageA}"`,
    ]);
    expect(copied(null)).not.toContain("data-from-page");
  });

  it("get their files copied to the page they are pasted on, before they are inserted", async () => {
    const html = copied(fakeFiles(pageA, [cat, dog], new Map()).store);
    const { store, asked } = fakeFiles(pageB, [], new Map([[cat, catHere]]));
    const page = openForPaste(["", "here"], store);
    paste(page, html);
    // Nothing is on the page while the server is asked.
    expect(shown(page)).toEqual(["", "here"]);
    await settled();
    expect(asked.copies).toEqual([[pageA, [cat, dog]]]);
    expect(shown(page)).toEqual(["image:", "file:", "here"]);
    expect(attributes(page, "fileId", "alt", "name").slice(0, 2)).toEqual([
      [catHere, "A cat", undefined],
      // This one could not be copied: it keeps its name and names no file.
      [null, undefined, "dog.pdf"],
    ]);
    act(() => {
      page.editor.commands.undo();
    });
    expect(shown(page)).toEqual(["", "here"]);
  });

  it("keep their words and lose the file when the other page cannot be read", async () => {
    const html = copied(fakeFiles(pageA, [cat, dog], new Map()).store);
    const page = openForPaste(["", "here"], fakeFiles(pageB, [], "refuses").store);
    paste(page, html);
    await settled();
    expect(attributes(page, "fileId", "alt")[0]).toEqual([null, "A cat"]);
  });

  it("are pasted as they are on their own page, and at once the second time", async () => {
    const { store, asked } = fakeFiles(pageA, [cat, dog], new Map());
    const html = copied(store);
    const page = openForPaste(["", "here"], store);
    paste(page, html);
    await settled();
    expect(asked).toEqual({ lists: 1, copies: [] });
    expect(attributes(page, "fileId").slice(0, 2)).toEqual([[cat], [dog]]);
    // Now the page is known to have them: nobody is asked, and the blocks are there at once.
    paste(page, html);
    expect(shown(page).filter((line) => line === "image:")).toHaveLength(2);
    expect(asked.lists).toBe(1);
  });

  it("name no file when nothing says where a file is from, or when it was deleted from this page", async () => {
    const unmarked = copied(null);
    const { store, asked } = fakeFiles(pageB, [], new Map([[cat, catHere]]));
    const page = openForPaste(["", "here"], store);
    paste(page, unmarked);
    await settled();
    expect(asked.copies).toEqual([]);
    expect(attributes(page, "fileId").slice(0, 2)).toEqual([[null], [null]]);
    const deleted = fakeFiles(pageA, [dog], new Map());
    const same = openForPaste(["", "here"], deleted.store);
    paste(same, copied(deleted.store));
    await settled();
    expect(deleted.asked.copies).toEqual([]);
    expect(attributes(same, "fileId").slice(0, 2)).toEqual([[null], [dog]]);
  });

  it("are pasted as they are in a document without a server", () => {
    const html = copied(fakeFiles(pageA, [cat, dog], new Map()).store);
    const page = openForPaste(["", "here"], null);
    paste(page, html);
    expect(attributes(page, "fileId").slice(0, 2)).toEqual([[cat], [dog]]);
  });
});

describe("somebody types in a block while another pastes into it", () => {
  it("keeps the typed words and everything pasted, the same for both", () => {
    const { a, b, sync } = openPair(["start ", "end"]);
    act(() => {
      a.editor.registerPlugin(pastePlugin(a.editor, null));
    });
    caretAt(a, [0, 6]);
    caretAt(b, [0, 0], [0, 0], { focus: false });
    typeText(b, "typed ");
    paste(a, gdocs);
    sync();
    expect(shown(a)).toEqual(shown(b));
    const all = shown(a).join("|");
    expect(all).toContain("typed ");
    expect(all).toContain("Trip plan");
    expect(all).toContain("todo:Book the hotel");
    expect(shown(a).at(-1)).toBe("end");
    const ids = attributes(a, "id").flat();
    expect(new Set(ids).size).toBe(ids.length);
  });
});
