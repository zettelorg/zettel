import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { caretAt, closePagesAfterEach, openPage, press, shown, type OpenPage } from "../testing";
import { setClientHeight } from "@/test/dom";

import { scroll, stopFrames, textAt } from "./testing";

closePagesAfterEach();
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const bar = () => screen.queryByRole("toolbar", { name: "Formatting" });
const button = (name: string) => screen.getByRole("button", { name });

/** The marks on the text of the first block, piece by piece: `["plain", "bold:marked"]`. */
const pieces = ({ editor }: OpenPage, block = 0): string[] =>
  editor.state.doc
    .child(block)
    .children.map((node) => [...node.marks.map((mark) => mark.type.name), node.text].join(":"));

function marked(lines: readonly string[], from: [number, number], to: [number, number]) {
  const page = openPage(lines);
  caretAt(page, from, to);
  return page;
}

describe("the bar over marked text", () => {
  it("is there for marked text only: not for a caret, not in code, not for whole blocks", () => {
    const page = marked(["hello world", "codeBlock:let x"], [0, 0], [0, 5]);
    expect(bar()).not.toBeNull();
    caretAt(page, [0, 2]);
    expect(bar()).toBeNull();
    caretAt(page, [1, 0], [1, 3]);
    expect(bar()).toBeNull();
    caretAt(page, [0, 0], [0, 5]);
    press(page, "Escape");
    expect(bar()).toBeNull();
  });

  it.each([
    ["Bold", "bold"],
    ["Italic", "italic"],
    ["Underline", "underline"],
    ["Strikethrough", "strike"],
    ["Code", "code"],
  ])("%s marks the text and says that it is marked", async (label, mark) => {
    const page = marked(["hello world"], [0, 0], [0, 5]);
    expect(button(label)).toHaveAttribute("aria-pressed", "false");
    await userEvent.click(button(label));
    expect(pieces(page)).toEqual([`${mark}:hello`, " world"]);
    expect(button(label)).toHaveAttribute("aria-pressed", "true");
    expect(page.editor.view.hasFocus()).toBe(true);
    await userEvent.click(button(label));
    expect(pieces(page)).toEqual(["hello world"]);
  });

  it("has a key for each mark", () => {
    const page = marked(["hello"], [0, 0], [0, 5]);
    press(page, "Mod-b");
    press(page, "Mod-i");
    expect(pieces(page)).toEqual(["bold:italic:hello"]);
  });

  it("is reached with Alt and F10, walked with the arrows, and left with Escape", async () => {
    const page = marked(["hello"], [0, 0], [0, 5]);
    expect(press(page, "Alt-F10")).toBe(true);
    const buttons = within(screen.getByRole("toolbar", { name: "Formatting" })).getAllByRole(
      "button",
    );
    expect(buttons[0]).toHaveFocus();
    await userEvent.keyboard("{ArrowRight}");
    expect(buttons[1]).toHaveFocus();
    await userEvent.keyboard("{ArrowLeft}{ArrowLeft}");
    expect(buttons.at(-1)).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  const colourMenu = async (group: string) => {
    await userEvent.click(button("Colour"));
    return within(await screen.findByRole("group", { name: group }));
  };
  const pick = (entries: Awaited<ReturnType<typeof colourMenu>>, name: string) =>
    userEvent.click(entries.getByRole("menuitem", { name: new RegExp(name) }));
  const paint = async (group: string, name: string) => pick(await colourMenu(group), name);

  it("colours the text and what is behind it, and takes a colour away again", async () => {
    const page = marked(["hello"], [0, 0], [0, 5]);
    await paint("Text colour", "Rose");
    await paint("Background", "Blue");
    const colour = () => page.editor.state.doc.child(0).firstChild?.marks[0]?.attrs;
    expect(colour()).toEqual({ text: "rose", background: "blue" });
    await paint("Text colour", "Default");
    expect(colour()).toEqual({ text: null, background: "blue" });
    await paint("Background", "Default");
    expect(pieces(page)).toEqual(["hello"]);
  });

  it("changes only the colour that is asked for, and each piece keeps its other one", async () => {
    const page = marked(["one two three"], [0, 0], [0, 3]);
    /** Each piece of the line: its text, its own colour, and the one behind it. */
    const colours = () =>
      page.editor.state.doc.child(0).children.map((node) => {
        const attrs: Record<string, unknown> = node.marks[0]?.attrs ?? {};
        return [node.text, attrs["text"] ?? null, attrs["background"] ?? null];
      });
    await paint("Text colour", "Blue");
    caretAt(page, [0, 4], [0, 7]);
    await paint("Background", "Amber");
    caretAt(page, [0, 0], [0, 13]);
    // Blue is the colour of a part of the marked text only: the menu names none as the one it has.
    const entries = await colourMenu("Text colour");
    expect(entries.queryByRole("menuitem", { current: true })).toBeNull();
    await pick(entries, "Rose");
    expect(colours()).toEqual([
      ["one ", "rose", null],
      ["two", "rose", "amber"],
      [" three", "rose", null],
    ]);
    await paint("Text colour", "Default");
    expect(colours()).toEqual([
      ["one ", null, null],
      ["two", null, "amber"],
      [" three", null, null],
    ]);
    act(() => {
      page.editor.commands.undo();
    });
    expect(colours()[1]).toEqual(["two", "rose", "amber"]);
  });

  it("names its keys as they are printed on the keyboard: ⌘ on a Mac", async () => {
    vi.spyOn(navigator, "platform", "get").mockReturnValue("MacIntel");
    marked(["hello"], [0, 0], [0, 5]);
    await userEvent.hover(button("Bold"));
    expect(await screen.findByText("⌘ B")).toBeInTheDocument();
  });

  it("is not there on a page that may only be read", () => {
    const page = marked(["hello"], [0, 0], [0, 5]);
    expect(bar()).not.toBeNull();
    act(() => page.editor.setEditable(false));
    expect(bar()).toBeNull();
    expect(press(page, "Alt-F10")).toBe(false);
    act(() => page.editor.setEditable(true));
    expect(bar()).not.toBeNull();
  });

  it("goes with its text when the page scrolls, once a frame, and hides while the text is out of view", () => {
    const frames = stopFrames();
    const page = marked(["hello world"], [0, 0], [0, 5]);
    frames.next();
    textAt(page, 300);
    scroll();
    scroll();
    scroll();
    expect(frames.waiting()).toBe(1);
    frames.next();
    // Above the text, which jsdom gives no height.
    expect(bar()?.style.top).toBe("294px");
    // A change of the page moves its text too.
    textAt(page, 500);
    caretAt(page, [0, 0], [0, 7]);
    frames.next();
    expect(bar()?.style.top).toBe("494px");
    textAt(page, -200);
    scroll();
    frames.next();
    expect(bar()).toBeNull();
    textAt(page, 120);
    act(() => {
      window.dispatchEvent(new Event("resize"));
    });
    frames.next();
    expect(bar()?.style.top).toBe("114px");
    // What a block above it draws later pushes the text down, without a change of the page.
    textAt(page, 260);
    act(() => setClientHeight(page.editor.view.dom, 900));
    frames.next();
    expect(bar()?.style.top).toBe("254px");
  });

  it("turns the block into another kind, and names the kind it is", async () => {
    const page = marked(["hello"], [0, 0], [0, 5]);
    await userEvent.click(button("Turn into: Text"));
    await userEvent.click(await screen.findByRole("menuitem", { name: /^Heading 2/ }));
    expect(shown(page)).toEqual(["heading:hello"]);
    expect(button("Turn into: Heading 2")).toBeInTheDocument();
  });
});
