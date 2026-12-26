import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import {
  caretAt,
  closePagesAfterEach,
  openPage,
  openPair,
  press,
  run,
  typeText,
  type OpenPage,
} from "../testing";
import { scroll, stopFrames, textAt } from "./testing";

closePagesAfterEach();
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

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

const field = () => screen.findByRole("textbox", { name: "Address" });
const dialog = () => screen.queryByRole("dialog", { name: "Link" });
const bubble = () => screen.queryByRole("toolbar", { name: "Link" });

/** Two people, and the first has marked "docs" and asked for a link. */
async function linking(lines: readonly string[], block: number) {
  const pair = openPair(lines);
  caretAt(pair.a, [block, 9], [block, 13]);
  expect(press(pair.a, "Mod-k")).toBe(true);
  expect(await field()).toHaveFocus();
  return pair;
}

/** Takes away what is marked, as the Delete key does. */
const deleteMarked = (page: OpenPage) =>
  run(page, (state, dispatch) => {
    dispatch?.(state.tr.deleteSelection());
    return true;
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

  it("is put on its text where that is by now: somebody wrote before it while the field was open", async () => {
    const { a, b, sync } = await linking(["read the docs"], 0);
    caretAt(b, [0, 0], [0, 0], { focus: false });
    typeText(b, "Please ");
    sync();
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

  it("is put on its text when somebody took away the words before it", async () => {
    const { a, b, sync } = await linking(["x", "read the docs"], 1);
    caretAt(b, [1, 0], [1, 5], { focus: false });
    deleteMarked(b);
    sync();
    await userEvent.keyboard("example.org/docs{Enter}");
    sync();
    for (const page of [a, b]) expect(pieces(page, 1)).toEqual(["the ", "link:docs"]);
  });

  it("closes its field, and writes nothing, when somebody took its text away", async () => {
    const { a, b, sync } = await linking(["read the docs", "second"], 0);
    caretAt(b, [0, 8], [0, 13], { focus: false });
    deleteMarked(b);
    sync();
    expect(dialog()).toBeNull();
    // The focus was in the field, and is not lost with it.
    expect(a.editor.view.hasFocus()).toBe(true);
    for (const page of [a, b]) expect(pieces(page)).toEqual(["read the"]);
  });

  it("closes its field when the focus goes back into the text", async () => {
    const page = marked(["read the docs", "second line"], [0, 9], [0, 13]);
    press(page, "Mod-k");
    await field();
    caretAt(page, [1, 6]);
    expect(dialog()).toBeNull();
    typeText(page, "ZZ");
    expect(pieces(page)).toEqual(["read the docs"]);
    expect(pieces(page, 1)).toEqual(["secondZZ line"]);
  });

  it("can only be opened on a page that may only be read: no field, no editing, no removing", async () => {
    const page = marked(["see docs"], [0, 4], [0, 8]);
    act(() => {
      page.editor.commands.setMark("link", { href: "https://example.org/" });
    });
    const buttons = () =>
      within(screen.getByRole("toolbar", { name: "Link" }))
        .getAllByRole("button")
        .map((button) => button.getAttribute("aria-label"));
    press(page, "Mod-k");
    await field();
    act(() => page.editor.setEditable(false));
    expect(dialog()).toBeNull();
    act(() => page.editor.setEditable(true));
    // The field does not come back by itself.
    expect(dialog()).toBeNull();
    caretAt(page, [0, 6]);
    expect(buttons()).toEqual(["Open link", "Edit link", "Remove link"]);
    act(() => page.editor.setEditable(false));
    expect(buttons()).toEqual(["Open link"]);
    expect(press(page, "Mod-k")).toBe(false);
    expect(dialog()).toBeNull();
  });

  it("keeps its field and its bar at the text when the page scrolls, and hides them out of view", async () => {
    const frames = stopFrames();
    const page = marked(["see docs"], [0, 4], [0, 8]);
    press(page, "Mod-k");
    await field();
    textAt(page, 300);
    scroll();
    frames.next();
    // Below the text, which is 20 high.
    expect(dialog()?.style.top).toBe("326px");
    textAt(page, 2000);
    scroll();
    frames.next();
    expect(dialog()).toBeNull();
    textAt(page, 100);
    scroll();
    frames.next();
    await userEvent.keyboard("example.org/a{Enter}");
    caretAt(page, [0, 6]);
    frames.next();
    expect(bubble()?.style.top).toBe("126px");
    textAt(page, -100);
    scroll();
    frames.next();
    expect(bubble()).toBeNull();
  });
});
