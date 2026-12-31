import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { testId } from "@/test/ids";
import { Toaster } from "@/ui";

import {
  caretAt,
  closePagesAfterEach,
  openPage,
  press,
  shown,
  typeText,
  type OpenPage,
} from "../testing";
import type { PageDirectory } from "../pages/directory";
import * as formatParts from "./formatParts";
import { sharedFormat } from "./lazy";
import { UNFETCHED } from "./range";
import { NO_BAR } from "./shown";
import { slowFormat, stopIdling } from "./testing";

// After the pages of the test are closed, which give back what they asked of the browser.
afterEach(() => {
  vi.unstubAllGlobals();
});
closePagesAfterEach();

let browser: ReturnType<typeof stopIdling>;
beforeEach(() => {
  browser = stopIdling();
});

const bar = () => screen.queryByRole("toolbar", { name: "Formatting" });
const field = () => screen.queryByRole("textbox", { name: "Address" });
const dialog = () => screen.queryByRole("dialog", { name: "Link" });
/** What the place of a bar or a field says while there is none. */
const note = () => screen.queryByRole("status");
/** How many toasts say that. A toast is hidden from a screen reader, which is read its words apart. */
const said = (words: string): number =>
  screen
    .queryAllByRole("alertdialog", { hidden: true })
    .filter((toast) => toast.textContent.includes(words)).length;

/** The marks on the text of the first block, piece by piece: `["plain", "bold:marked"]`. */
const pieces = ({ editor }: OpenPage): string[] =>
  editor.state.doc
    .child(0)
    .children.map((node) => [...node.marks.map((mark) => mark.type.name), node.text].join(":"));

/** A page whose bar and link editor come when the test says so. */
function openEarly(lines: readonly string[]) {
  const slow = slowFormat();
  return { slow, page: openPage(lines, { ui: [{ loadFormat: slow.load }] }) };
}

describe("what draws marked text and links, fetched after the page has opened", () => {
  it("is the file of its own that a page fetches when nothing else is said", () => {
    expect(sharedFormat.here()).toBe(formatParts);
  });

  it("is fetched when the browser has nothing else to do, and then the bar is there at once", async () => {
    const { slow, page } = openEarly(["hello world"]);
    expect(slow.load).not.toHaveBeenCalled();
    browser.idle();
    expect(slow.load).toHaveBeenCalledTimes(1);
    await slow.arrive();
    expect(bar()).toBeNull();
    caretAt(page, [0, 0], [0, 5]);
    expect(bar()).not.toBeNull();
    expect(slow.load).toHaveBeenCalledTimes(1);
  });

  it("is not fetched by a page on which nobody marks text and that never has nothing to do", () => {
    const load = vi.fn(() => Promise.reject(new Error("Nothing asked for the bar")));
    const page = openPage(["hello world", "second"], { ui: [{ loadFormat: load }] });
    caretAt(page, [0, 3]);
    act(() => {
      page.editor.commands.insertContent("lo, hel");
    });
    press(page, "Mod-b");
    caretAt(page, [1, 2]);
    expect(shown(page)).toEqual(["hello, hello world", "second"]);
    act(() => page.editor.destroy());
    // A page that is closed has taken back what it asked of the browser.
    browser.idle();
    expect(load).not.toHaveBeenCalled();
  });

  it("is asked for at once when text is marked first, and the bar is there when it has come", async () => {
    const { slow, page } = openEarly(["hello world"]);
    expect(note()).toBeNull();
    caretAt(page, [0, 0], [0, 5]);
    expect(slow.load).toHaveBeenCalledTimes(1);
    expect(bar()).toBeNull();
    // Its place says that it is on its way, for as long as text is marked.
    expect(note()).toHaveTextContent("Loading…");
    caretAt(page, [0, 2]);
    expect(note()).toBeNull();
    // Marking more asks for nothing more.
    caretAt(page, [0, 0], [0, 7]);
    browser.idle();
    expect(slow.load).toHaveBeenCalledTimes(1);
    await slow.arrive();
    expect(note()).toBeNull();
    expect(bar()).not.toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Bold" }));
    expect(pieces(page)).toEqual(["bold:hello w", "orld"]);
  });

  it("is asked for when the caret stands in a link, whose bar comes with it", async () => {
    const { slow, page } = openEarly(["read the docs"]);
    caretAt(page, [0, 9], [0, 13]);
    act(() => {
      page.editor.commands.setMark("link", { href: "https://example.org" });
    });
    await slow.arrive();
    caretAt(page, [0, 11]);
    expect(screen.getByRole("toolbar", { name: "Link" })).toHaveTextContent("example.org");
  });

  it("takes no focus for a bar that is still to come", async () => {
    const { slow, page } = openEarly(["hello"]);
    caretAt(page, [0, 0], [0, 5]);
    expect(press(page, "Alt-F10")).toBe(false);
    await slow.arrive();
    expect(page.editor.view.hasFocus()).toBe(true);
    expect(press(page, "Alt-F10")).toBe(true);
    expect(screen.getAllByRole("button")[0]).toHaveFocus();
  });
});

describe("Ctrl and K before the field of a link is fetched", () => {
  it("opens the field when it has come, for the text that was marked, and nothing typed meanwhile goes into the page", async () => {
    const { slow, page } = openEarly(["read the docs"]);
    caretAt(page, [0, 9], [0, 13]);
    expect(press(page, "Mod-k")).toBe(true);
    expect(dialog()).toBeNull();
    // The keyboard is held outside the text: what is typed now would replace the marked words.
    expect(page.editor.view.hasFocus()).toBe(false);
    expect(field()).toHaveFocus();
    expect(note()).toHaveTextContent("Loading…");
    await userEvent.keyboard("example{Enter}");
    expect(shown(page)).toEqual(["read the docs"]);
    await slow.arrive();
    // The field begins with what was typed for it, and the typing goes on in it.
    expect(dialog()).not.toBeNull();
    expect(field()).toHaveFocus();
    expect(field()).toHaveValue("example");
    await userEvent.keyboard(".org/docs{Enter}");
    expect(pieces(page)).toEqual(["read the ", "link:docs"]);
    expect(page.editor.state.doc.child(0).lastChild?.marks[0]?.attrs["href"]).toBe(
      "https://example.org/docs",
    );
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  it("keeps the text of the link while others write before it", async () => {
    const { slow, page } = openEarly(["read the docs"]);
    caretAt(page, [0, 9], [0, 13]);
    press(page, "Mod-k");
    act(() => {
      page.editor.view.dispatch(page.editor.state.tr.insertText("Please ", 1));
    });
    await slow.arrive();
    await userEvent.keyboard("example.org{Enter}");
    expect(pieces(page)).toEqual(["Please read the ", "link:docs"]);
  });

  it("is given up with Escape, which leaves the words marked and the keyboard in the text", async () => {
    const { slow, page } = openEarly(["read the docs"]);
    caretAt(page, [0, 9], [0, 13]);
    press(page, "Mod-k");
    await userEvent.keyboard("{Escape}");
    expect(page.editor.view.hasFocus()).toBe(true);
    const { from, to } = page.editor.state.selection;
    expect(page.editor.state.doc.textBetween(from, to)).toBe("docs");
    expect(field()).toBeNull();
    await slow.arrive();
    expect(field()).toBeNull();
    expect(bar()).not.toBeNull();
  });

  it("is given up when the page may no longer be changed", async () => {
    const { slow, page } = openEarly(["read the docs"]);
    caretAt(page, [0, 9], [0, 13]);
    press(page, "Mod-k");
    act(() => page.editor.setEditable(false));
    expect(field()).toBeNull();
    await slow.arrive();
    expect(field()).toBeNull();
  });
});

describe("what draws marked text and links, when it cannot be fetched", () => {
  it("leaves the page without a bar, and the keys for marks work as before", async () => {
    const { slow, page } = openEarly(["hello world"]);
    caretAt(page, [0, 0], [0, 5]);
    await slow.fail();
    expect(bar()).toBeNull();
    expect(note()).toHaveTextContent(NO_BAR);
    press(page, "Mod-b");
    press(page, "Mod-i");
    expect(pieces(page)).toEqual(["bold:italic:hello", " world"]);
    // Whoever marks text again asks once more.
    caretAt(page, [0, 8]);
    caretAt(page, [0, 6], [0, 11]);
    expect(slow.load).toHaveBeenCalledTimes(2);
    await slow.arrive();
    expect(bar()).not.toBeNull();
  });

  it("says so once when Ctrl and K is pressed, and gives the keyboard back to the text", async () => {
    const toasts = render(<Toaster />);
    const { slow, page } = openEarly(["read the docs"]);
    caretAt(page, [0, 9], [0, 13]);
    await slow.fail();
    expect(said(UNFETCHED)).toBe(0);
    // The key asks once more, however often it is pressed.
    expect(press(page, "Mod-k")).toBe(true);
    expect(press(page, "Mod-k")).toBe(true);
    expect(slow.load).toHaveBeenCalledTimes(2);
    await slow.fail();
    expect(said(UNFETCHED)).toBe(1);
    expect(field()).toBeNull();
    expect(page.editor.view.hasFocus()).toBe(true);
    // Nothing is left marked for the next letter to replace.
    expect(page.editor.state.selection.empty).toBe(true);
    expect(shown(page)).toEqual(["read the docs"]);
    // Before the page is closed, which empties the window.
    toasts.unmount();
  });

  it("opens the field after all when the next try brings it", async () => {
    const toasts = render(<Toaster />);
    const { slow, page } = openEarly(["read the docs"]);
    caretAt(page, [0, 9], [0, 13]);
    await slow.fail();
    press(page, "Mod-k");
    await slow.arrive();
    expect(dialog()).not.toBeNull();
    expect(field()).toHaveFocus();
    expect(said(UNFETCHED)).toBe(0);
    toasts.unmount();
  });
});

describe("a menu that opens while typing, before what draws its lines has come", () => {
  const options = () => screen.queryAllByRole("option").map((one) => one.textContent);
  const typing = (words: string) => {
    const opened = openEarly([""]);
    caretAt(opened.page, [0, 0]);
    typeText(opened.page, words);
    return opened;
  };

  it("has the names at once, and every key and the mouse work on them", () => {
    const { page } = typing("/head");
    expect(options()).toEqual(["Heading 1", "Heading 2", "Heading 3"]);
    expect(screen.getByRole("listbox", { name: "Blocks" })).toBeInTheDocument();
    press(page, "ArrowDown");
    const meant = screen.getByRole("option", { selected: true });
    expect(meant).toHaveTextContent("Heading 2");
    expect(page.editor.view.dom).toHaveAttribute("aria-activedescendant", meant.id);
    press(page, "Enter");
    typeText(page, "Plan");
    expect(shown(page)).toEqual(["heading:Plan"]);
    press(page, "Enter");
    typeText(page, "/quote");
    act(() => screen.getByRole("option").click());
    expect(shown(page)).toEqual(["heading:Plan", "quote:"]);
  });

  it("keeps the line that Enter would take in sight", () => {
    const { page } = typing("/");
    const scrolled = vi.spyOn(Element.prototype, "scrollIntoView");
    press(page, "ArrowUp");
    const last = screen.getByRole("option", { selected: true });
    expect(last).toBe(screen.getAllByRole("option").at(-1));
    expect(scrolled.mock.contexts.at(-1)).toBe(last);
    scrolled.mockRestore();
  });

  it("tells two pages of one name apart by where they are", () => {
    const slow = slowFormat();
    const [one, other] = ["Garden", "Work"].map((place, index) => ({
      id: testId("PageId", index),
      title: "Plan",
      icon: null,
      place,
    }));
    if (!one || !other) throw new Error("There are two");
    const pages: PageDirectory = {
      find: () => one,
      subscribe: () => () => undefined,
      search: () => [one, other],
      href: () => "",
      open: () => undefined,
      createSubpage: () => Promise.reject(new Error("No page is made here")),
    };
    const page = openPage([""], { ui: [{ loadFormat: slow.load, pages }] });
    caretAt(page, [0, 0]);
    typeText(page, "[[");
    expect(options()).toEqual(["Plan Garden", "Plan Work"]);
  });

  it("asks for it at the first sign, and shows the same list with its signs then", async () => {
    const { page, slow } = typing("/");
    expect(slow.load).toHaveBeenCalledTimes(1);
    typeText(page, "head");
    press(page, "ArrowDown");
    await slow.arrive();
    expect(screen.getByRole("group", { name: "Basic blocks" })).toBeInTheDocument();
    expect(screen.getByRole("option", { selected: true })).toHaveTextContent(
      "Heading 2Section heading",
    );
  });

  it("goes on working where it cannot be fetched, and tries again with the next menu", async () => {
    const { page, slow } = typing("/head");
    await slow.fail();
    expect(options()).toEqual(["Heading 1", "Heading 2", "Heading 3"]);
    press(page, "Enter");
    expect(shown(page)).toEqual(["heading:"]);
    typeText(page, "/");
    expect(slow.load).toHaveBeenCalledTimes(2);
  });
});
