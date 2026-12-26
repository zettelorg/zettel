import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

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

closePagesAfterEach();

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

  it("colours the text and what is behind it, and takes a colour away again", async () => {
    const page = marked(["hello"], [0, 0], [0, 5]);
    const paint = async (group: string, name: string) => {
      await userEvent.click(button("Colour"));
      const entries = within(await screen.findByRole("group", { name: group }));
      await userEvent.click(entries.getByRole("menuitem", { name: new RegExp(name) }));
    };
    await paint("Text colour", "Rose");
    await paint("Background", "Blue");
    const colour = () => page.editor.state.doc.child(0).firstChild?.marks[0]?.attrs;
    expect(colour()).toEqual({ text: "rose", background: "blue" });
    await paint("Text colour", "Default");
    expect(colour()).toEqual({ text: null, background: "blue" });
    await paint("Background", "Default");
    expect(pieces(page)).toEqual(["hello"]);
  });

  it("turns the block into another kind, and names the kind it is", async () => {
    const page = marked(["hello"], [0, 0], [0, 5]);
    await userEvent.click(button("Turn into: Text"));
    await userEvent.click(await screen.findByRole("menuitem", { name: /^Heading 2/ }));
    expect(shown(page)).toEqual(["heading:hello"]);
    expect(button("Turn into: Heading 2")).toBeInTheDocument();
  });
});

describe("a link", () => {
  const field = () => screen.findByRole("textbox", { name: "Address" });

  it("is made with Ctrl and K: the address is typed, and Enter puts it on the marked text", async () => {
    const { a, b, sync } = openPair(["read the docs"]);
    caretAt(a, [0, 9], [0, 13]);
    expect(press(a, "Mod-k")).toBe(true);
    expect(await field()).toHaveFocus();
    // Somebody else writes in the block meanwhile: only a mark is added, so nothing of it is lost.
    caretAt(b, [0, 0], [0, 0], { focus: false });
    typeText(b, "Please ");
    await userEvent.keyboard("example.org/docs{Enter}");
    sync();
    for (const page of [a, b]) {
      expect(pieces(page)).toEqual(["Please read the ", "link:docs"]);
      expect(page.editor.state.doc.child(0).lastChild?.marks[0]?.attrs["href"]).toBe(
        "https://example.org/docs",
      );
    }
    expect(a.editor.view.hasFocus()).toBe(true);
  });

  it("refuses an address a link may not lead to, and says so", async () => {
    const page = marked(["click me"], [0, 0], [0, 5]);
    press(page, "Mod-k");
    await field();
    await userEvent.keyboard("javascript:alert(1){Enter}");
    expect(await screen.findByText(/A link cannot lead there/)).toBeInTheDocument();
    expect(await field()).toHaveAttribute("aria-invalid", "true");
    expect(pieces(page)).toEqual(["click me"]);
    await userEvent.keyboard("{Escape}");
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  it("shows where it leads while the caret is in it, and can be opened, edited and removed", async () => {
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const page = marked(["see docs"], [0, 4], [0, 8]);
    press(page, "Mod-k");
    await field();
    await userEvent.keyboard("https://example.org/{Enter}");
    caretAt(page, [0, 6]);
    const group = within(screen.getByRole("toolbar", { name: "Link" }));
    expect(screen.getByRole("toolbar", { name: "Link" })).toHaveTextContent("example.org");
    await userEvent.click(group.getByRole("button", { name: "Open link" }));
    expect(open).toHaveBeenCalledWith("https://example.org/", "_blank", "noopener,noreferrer");
    // Ctrl and K with the caret in a link edits that link, whole.
    press(page, "Mod-k");
    expect(await field()).toHaveValue("https://example.org/");
    await userEvent.clear(await field());
    await userEvent.keyboard("{Enter}");
    expect(pieces(page)).toEqual(["see docs"]);
  });

  it("is removed by its button, and leaves the key to others when nothing is marked", async () => {
    const page = marked(["see docs"], [0, 4], [0, 8]);
    act(() => {
      page.editor.commands.setMark("link", { href: "https://example.org/" });
    });
    caretAt(page, [0, 5]);
    await userEvent.click(screen.getByRole("button", { name: "Remove link" }));
    expect(pieces(page)).toEqual(["see docs"]);
    caretAt(page, [0, 1]);
    expect(press(page, "Mod-k")).toBe(false);
  });
});
