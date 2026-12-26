import { act, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Toaster } from "@/ui";

import { sharedFiles } from "../files/lazy";
import { png } from "../files/testing";
import { caretAt, closePagesAfterEach, type OpenPage, shown, typeText } from "../testing";
import * as cleanParts from "./clean";
import { gdocs } from "./fixtures/gdocs";
import { UNCLEANED } from "./late";
import { lazyCleaning, sharedCleaning } from "./lazy";
import {
  attributes,
  type Given,
  linkOn,
  openForPaste,
  pasteEvent,
  pastePlain,
  runs,
  slowCleaning,
} from "./testing";

// After the pages of the test are closed, which give back what they asked of the browser.
afterEach(() => {
  vi.unstubAllGlobals();
});
closePagesAfterEach();

/** A page whose cleaning comes when the test says so. */
function openEarly(lines: readonly string[] = [""]) {
  const slow = slowCleaning();
  return { slow, page: openForPaste(lines, null, sharedFiles, slow.lazy) };
}

/** The same paste on a page that has its cleaning. */
function pastedNow(lines: readonly string[], at: [number, number], given: Given): OpenPage {
  const page = openForPaste(lines);
  caretAt(page, at);
  expect(pasteEvent(page, given)).toBe(true);
  return page;
}

const undo = ({ editor }: OpenPage) => {
  act(() => {
    editor.commands.undo();
  });
};

const said = (words: string): number => screen.queryAllByText(words).length;

const title = "<h2>Title</h2><ul><li>item</li></ul>";

const kindOf = (type: string) => (type === "text/html" ? "html" : "text");

/** A drop on the block at `onto`, as the browser sends it. */
function drop({ editor }: OpenPage, onto: number, given: Given): boolean {
  vi.stubGlobal("ClipboardEvent", Event);
  Object.assign(document, { elementFromPoint: () => editor.view.dom.children.item(onto) });
  const event = new Event("drop", { cancelable: true });
  const types = ["text/html", "text/plain"];
  const dataTransfer = { files: [], types, getData: (type: string) => given[kindOf(type)] ?? "" };
  Object.assign(event, { dataTransfer, clientX: 0, clientY: 0 });
  act(() => {
    editor.view.dom.dispatchEvent(event);
  });
  return event.defaultPrevented;
}

describe("HTML that is pasted before what reads it has been fetched", () => {
  it("is taken at once, and arrives as the same blocks as a paste that came later", async () => {
    const { slow, page } = openEarly(["start ", "end"]);
    caretAt(page, [0, 6]);
    expect(pasteEvent(page, { html: gdocs, text: "Trip plan" })).toBe(true);
    expect(slow.load).toHaveBeenCalledTimes(1);
    expect(shown(page)).toEqual(["start ", "end"]);
    await slow.arrive();
    const later = pastedNow(["start ", "end"], [0, 6], { html: gdocs, text: "Trip plan" });
    expect(shown(page)).toEqual(shown(later));
    expect(shown(page)).toContain("todo:Book the hotel");
    expect(runs(page, 1)).toEqual(runs(later, 1));
    expect(attributes(page, "kind", "level", "checked")).toEqual(
      attributes(later, "kind", "level", "checked"),
    );
  });

  it("goes where the selection is when it has come, and is taken back alone", async () => {
    const { slow, page } = openEarly(["start ", "end"]);
    caretAt(page, [0, 6]);
    typeText(page, "aa ");
    pasteEvent(page, { html: title, text: "Title\nitem" });
    caretAt(page, [1, 3]);
    await slow.arrive();
    expect(shown(page)).toEqual(["start aa ", "endTitle", "bulleted:item"]);
    typeText(page, "s");
    undo(page);
    expect(shown(page)).toEqual(["start aa ", "endTitle", "bulleted:item"]);
    undo(page);
    expect(shown(page)).toEqual(["start aa ", "end"]);
  });

  it("is its text in a code block, as it is for a paste that came later", async () => {
    const { slow, page } = openEarly(["codeBlock:"]);
    pasteEvent(page, { html: "<p><b>a</b></p><p>b</p>", text: "a\n  b" });
    await slow.arrive();
    const given = { html: "<p><b>a</b></p><p>b</p>", text: "a\n  b" };
    expect(shown(page)).toEqual(shown(pastedNow(["codeBlock:"], [0, 0], given)));
    expect(shown(page)).toEqual(["codeBlock:a\n  b"]);
  });

  it("keeps the order of what was pasted meanwhile", async () => {
    const { slow, page } = openEarly();
    pasteEvent(page, { html: "<p>one</p><p>two</p>", text: "one\ntwo" });
    pasteEvent(page, { text: " three" });
    pasteEvent(page, { html: "<b>four</b>", text: "four" });
    expect(slow.load).toHaveBeenCalledTimes(1);
    await slow.arrive();
    expect(shown(page)).toEqual(["one", "two threefour"]);
    expect(runs(page, 1)).toEqual(["two three", "four:bold"]);
  });

  it("is left alone on a page that is closed or may only be read by then", async () => {
    const closed = openEarly(["a"]);
    pasteEvent(closed.page, { html: title, text: "Title" });
    act(() => closed.page.editor.destroy());
    await closed.slow.arrive();
    const read = openEarly(["a"]);
    pasteEvent(read.page, { html: title, text: "Title" });
    act(() => read.page.editor.setEditable(false));
    await read.slow.arrive();
    expect(shown(read.page)).toEqual(["a"]);
  });

  it("is left to the browser in the middle of a composition, as any paste is then", () => {
    const { slow, page } = openEarly(["a"]);
    const { dom } = page.editor.view;
    act(() => {
      dom.dispatchEvent(new Event("compositionstart"));
    });
    expect(pasteEvent(page, { html: title, text: "Title" })).toBe(false);
    expect(slow.load).not.toHaveBeenCalled();
    act(() => {
      dom.dispatchEvent(new Event("compositionend"));
    });
    expect(pasteEvent(page, { html: title, text: "Title" })).toBe(true);
  });

  it("is not taken from somebody who may only read, and fetches nothing", () => {
    const { slow, page } = openEarly(["a"]);
    act(() => page.editor.setEditable(false));
    expect(pasteEvent(page, { html: title, text: "Title" })).toBe(false);
    expect(slow.load).not.toHaveBeenCalled();
  });
});

describe("plain text that is pasted before what reads HTML has been fetched", () => {
  it("is pasted when it has come, as the text it is", async () => {
    const { slow, page } = openEarly(["a"]);
    caretAt(page, [0, 1]);
    expect(pasteEvent(page, { text: "# Title\n- item" })).toBe(true);
    expect(shown(page)).toEqual(["a"]);
    await slow.arrive();
    expect(shown(page)).toEqual(["a# Title", "- item"]);
    expect(shown(page)).toEqual(shown(pastedNow(["a"], [0, 1], { text: "# Title\n- item" })));
  });

  it("is a link when it is an address, on the words that are marked by then", async () => {
    const { slow, page } = openEarly(["see ", "read the manual"]);
    caretAt(page, [0, 4]);
    pasteEvent(page, { text: "https://example.org/a" });
    await slow.arrive();
    expect(runs(page, 0)).toEqual(["see ", "https://example.org/a:link"]);
    expect(linkOn(page, "https://example.org/a")).toBe("https://example.org/a");
    undo(page);
    expect(runs(page, 0)).toEqual(["see "]);
    const marked = openEarly(["read the manual"]);
    pasteEvent(marked.page, { text: "www.example.org" });
    caretAt(marked.page, [0, 9], [0, 15]);
    await marked.slow.arrive();
    expect(runs(marked.page, 0)).toEqual(["read the ", "manual:link"]);
    expect(linkOn(marked.page, "manual")).toBe("https://www.example.org");
  });
});

describe("a paste when what reads HTML cannot be fetched", () => {
  it("is the plain text, and says that the formatting is gone", async () => {
    const { slow, page } = openEarly(["a"]);
    const toasts = render(<Toaster />);
    caretAt(page, [0, 1]);
    pasteEvent(page, { html: title, text: "Title\nitem" });
    await slow.fail();
    expect(shown(page)).toEqual(["aTitle", "item"]);
    expect((await screen.findAllByText("Pasted without its formatting")).length).toBeGreaterThan(0);
    expect(said(UNCLEANED)).toBeGreaterThan(0);
    undo(page);
    expect(shown(page)).toEqual(["a"]);
    // The next paste asks for it again.
    pasteEvent(page, { html: title, text: "Title\nitem" });
    expect(slow.load).toHaveBeenCalledTimes(2);
    await slow.arrive();
    expect(shown(page)).toEqual(["aTitle", "bulleted:item"]);
    toasts.unmount();
  });

  it("says nothing about text that had no formatting, and all about HTML that came alone", async () => {
    const plain = openEarly(["a"]);
    const toasts = render(<Toaster />);
    pasteEvent(plain.page, { text: "plain " });
    await plain.slow.fail();
    expect(shown(plain.page)).toEqual(["plain a"]);
    expect(said(UNCLEANED)).toBe(0);
    const alone = openEarly(["a"]);
    pasteEvent(alone.page, { html: title });
    await alone.slow.fail();
    expect(shown(alone.page)).toEqual(["a"]);
    expect((await screen.findAllByText("Nothing was pasted")).length).toBeGreaterThan(0);
    toasts.unmount();
  });
});

describe("a paste with files before what reads HTML has been fetched", () => {
  it("is left to whoever takes files, and fetches nothing", () => {
    const { slow, page } = openEarly(["a"]);
    pasteEvent(page, { files: [png()] });
    pasteEvent(page, { files: [png()], html: '<img src="https://example.org/cat.png">' });
    expect(slow.load).not.toHaveBeenCalled();
    expect(shown(page).join("|")).not.toContain("cat.png");
  });

  it("is read for itself: nothing of it is kept for whatever comes next", () => {
    const { slow, page } = openEarly(["a"]);
    const picture = { files: [png()], html: '<img src="https://example.org/cat.png">' };
    pasteEvent(page, picture);
    expect(pasteEvent(page, {})).toBe(false);
    pasteEvent(page, picture);
    drop(page, 0, {});
    pasteEvent(page, picture);
    pastePlain(page, "x");
    expect(shown(page)).toEqual(["xa"]);
    expect(slow.load).not.toHaveBeenCalled();
  });

  it("waits like any other when it is text that a picture of it came along with", async () => {
    const { slow, page } = openEarly(["a"]);
    caretAt(page, [0, 1]);
    const given = { files: [png()], html: gdocs, text: "Trip plan" };
    expect(pasteEvent(page, given)).toBe(true);
    expect(slow.load).toHaveBeenCalledTimes(1);
    expect(shown(page)).toEqual(["a"]);
    await slow.arrive();
    expect(shown(page)).toEqual(shown(pastedNow(["a"], [0, 1], given)));
    expect(shown(page)).toContain("todo:Book the hotel");
  });
});

describe("HTML that is dropped before what reads it has been fetched", () => {
  it("is pasted where it was dropped when it has come, and never as it came", async () => {
    const { slow, page } = openEarly(["a", "b"]);
    caretAt(page, [0, 0]);
    expect(drop(page, 1, { html: title, text: "Title\nitem" })).toBe(true);
    expect(slow.load).toHaveBeenCalledTimes(1);
    expect(shown(page)).toEqual(["a", "b"]);
    await slow.arrive();
    expect(shown(page)).toEqual(["a", "Title", "bulleted:itemb"]);
  });

  it("is dropped as ever once it is here", () => {
    const page = openForPaste(["a", "b"]);
    expect(drop(page, 1, { html: gdocs, text: "Trip plan" })).toBe(true);
    expect(shown(page)).toContain("todo:Book the hotel");
  });
});

describe("what reads the HTML of other programs", () => {
  it("is fetched when the browser has nothing else to do, and not for a page that is closed", () => {
    const idle: (() => void)[] = [];
    const givenUp = vi.fn<(asked: number) => void>();
    vi.stubGlobal("requestIdleCallback", (task: () => void) => idle.push(task));
    vi.stubGlobal("cancelIdleCallback", givenUp);
    const { slow, page } = openEarly(["a"]);
    typeText(page, "typed");
    expect(slow.load).not.toHaveBeenCalled();
    // Other parts of the page wait for the same moment.
    const mine = idle.findIndex((task) => {
      task();
      return slow.load.mock.calls.length > 0;
    });
    const asked = mine + 1;
    expect(asked).toBeGreaterThan(0);
    expect(slow.load).toHaveBeenCalledTimes(1);
    act(() => page.editor.destroy());
    expect(givenUp).toHaveBeenCalledWith(asked);
  });

  it("is never fetched for a page on which nobody pastes and that is never idle", () => {
    vi.stubGlobal("requestIdleCallback", () => 1);
    vi.stubGlobal("cancelIdleCallback", () => undefined);
    const load = vi.fn(() => Promise.reject(new Error("Nobody asked for the cleaning")));
    const page = openForPaste(["a"], null, sharedFiles, lazyCleaning(load));
    typeText(page, "typed");
    caretAt(page, [0, 2]);
    act(() => page.editor.destroy());
    expect(load).not.toHaveBeenCalled();
  });

  it("is the file of its own that a page fetches when nothing else is said", () => {
    expect(sharedCleaning.here()).toBe(cleanParts);
  });
});
