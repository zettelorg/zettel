import { act, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { parseId } from "@/api/boundary";

import { pasteText } from "../../fuzz/client";
import type { PageDirectory, PageEntry } from "../pages/directory";
import {
  caretAt,
  closePagesAfterEach,
  openPage,
  openPair,
  press,
  shown,
  typeText,
  type OpenPage,
} from "../testing";
import { openMenu } from "./suggest";

closePagesAfterEach();

/** A workspace with one page, which any words find. */
function workspace(): PageDirectory {
  const id = parseId("PageId", "aaaaaaaa-0000-4000-8000-000000000000");
  if (id === null) throw new Error("Not an id");
  const home: PageEntry = { id, title: "Home", icon: null, place: "" };
  return {
    find: () => home,
    subscribe: () => () => undefined,
    search: () => [home],
    href: () => "",
    open: () => undefined,
    createSubpage: () => Promise.reject(new Error("No page is made here")),
  };
}

function typed(text: string, lines: readonly string[] = [""]) {
  const page = openPage(lines, { ui: [{ pages: workspace() }] });
  caretAt(page, [0, lines[0]?.length ?? 0]);
  typeText(page, text);
  return page;
}

const menu = () => screen.queryByRole("listbox");

describe("a sign that opens a menu while typing", () => {
  it.each(["/", "@", "[["])("%s asks when it is typed, and Enter takes what is offered", (sign) => {
    const page = typed(`see ${sign}`);
    expect(menu()).not.toBeNull();
    press(page, "Enter");
    expect(shown(page)).not.toEqual([`see ${sign}`, ""]);
  });

  it.each(["1 / 2", "rent @ home", "see [[ 1 ]]", "a /\u00a0b"])(
    "is a sign in a sentence with a space behind it: %s",
    (sentence) => {
      const page = typed(sentence);
      expect(menu()).toBeNull();
      press(page, "Enter");
      expect(shown(page)).toEqual([sentence, ""]);
    },
  );

  it.each(["@", "[["])("%s asks right behind words that are written without spaces", (sign) => {
    typed(sign, ["東京"]);
    expect(menu()).not.toBeNull();
  });

  it.each(["@", "[["])("%s is part of a word that it is typed in", (sign) => {
    const page = typed(sign, ["name"]);
    expect(menu()).toBeNull();
    typeText(page, "x");
    expect(shown(page)).toEqual([`name${sign}x`]);
  });

  it("is text when it is pasted, cut free or dropped: only typing asks", () => {
    const page = typed("see ");
    act(() => pasteText(page, "/"));
    expect(shown(page)).toEqual(["see /"]);
    expect(menu()).toBeNull();
    // What the browser does for a drop and for Ctrl+X, as ProseMirror dispatches them.
    act(() => {
      const { state, view } = page.editor;
      view.dispatch(state.tr.insertText(" @").setMeta("uiEvent", "drop"));
    });
    expect(menu()).toBeNull();
    caretAt(page, [0, 7], [0, 7]);
    typeText(page, "x");
    expect(menu()).toBeNull();
    caretAt(page, [0, 7], [0, 8]);
    act(() => {
      const { state, view } = page.editor;
      view.dispatch(state.tr.deleteSelection().setMeta("uiEvent", "cut"));
    });
    expect(shown(page)).toEqual(["see / @"]);
    expect(menu()).toBeNull();
    // The same sign, typed, asks.
    typeText(page, " @");
    expect(menu()).not.toBeNull();
  });

  it("closes its menu when the keyboard leaves the text", () => {
    const page = typed("/");
    expect(menu()).not.toBeNull();
    act(() => page.editor.view.dom.blur());
    expect(menu()).toBeNull();
    expect(shown(page)).toEqual(["/"]);
  });
});

describe("a menu that is open while somebody else writes", () => {
  /** Ana has typed " /hea" behind "note", and Bob has that on his page. */
  function asking() {
    const pair = openPair(["note", "below"]);
    caretAt(pair.a, [0, 4]);
    typeText(pair.a, " /hea");
    pair.sync();
    expect(openMenu(pair.a.editor.state)?.query).toBe("hea");
    return pair;
  }

  it.each([
    [
      "types in front of the sign",
      (b: OpenPage) => typeText(b, "QQ"),
      ["QQnote ", "heading:ding", "below"],
    ],
    [
      "moves the block down",
      (b: OpenPage) => press(b, "Mod-Shift-ArrowDown"),
      ["below", "note ", "heading:ding"],
    ],
  ])("finds its sign again when the other %s, and goes on with the words", (_, change, after) => {
    const { a, b, sync } = asking();
    caretAt(b, [0, 0], [0, 0], { focus: false });
    change(b);
    sync();
    expect(openMenu(a.editor.state)?.query).toBe("hea");
    expect(menu()).not.toBeNull();
    typeText(a, "d");
    expect(openMenu(a.editor.state)?.query).toBe("head");
    press(a, "Enter");
    typeText(a, "ding");
    sync();
    for (const page of [a, b]) expect(shown(page)).toEqual(after);
  });
});
