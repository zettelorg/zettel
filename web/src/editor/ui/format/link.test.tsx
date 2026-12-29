import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { desktopApp, hasTabs, type ZettelDesktop } from "@/lib/desktop";

import {
  caretAt,
  closePagesAfterEach,
  openPage,
  openPair,
  press,
  run,
  shown,
  typeText,
  type OpenPage,
} from "../testing";
import { scroll, stopFrames, textAt } from "./testing";

// The desktop app is around the page when a test says so: only `lib/desktop.ts` knows how it is asked.
vi.mock(import("@/lib/desktop"), async (real) => {
  const desktop = await real();
  return {
    ...desktop,
    desktopApp: vi.fn(desktop.desktopApp),
    hasTabs: vi.fn(desktop.hasTabs),
  };
});

closePagesAfterEach();
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.mocked(hasTabs).mockReturnValue(true);
  vi.mocked(desktopApp).mockReturnValue(null);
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
    // Its words are still there and still marked, as they were when the field opened.
    const { from, to } = page.editor.state.selection;
    expect(page.editor.state.doc.textBetween(from, to)).toBe("click");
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

  it("is opened by the browser of the system in the desktop app, which the address is handed to", async () => {
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const outside = vi.fn<ZettelDesktop["openExternal"]>();
    vi.mocked(hasTabs).mockReturnValue(false);
    vi.mocked(desktopApp).mockReturnValue({
      version: "0.1.0",
      notify: vi.fn(),
      setUnread: vi.fn(),
      openExternal: outside,
    });
    const page = marked(["see docs"], [0, 4], [0, 8]);
    act(() => {
      page.editor.commands.setMark("link", { href: "https://example.org/" });
    });
    caretAt(page, [0, 5]);
    await userEvent.click(screen.getByRole("button", { name: "Open link" }));
    // The app opens an address for a press on the page, and a new window for none.
    expect(outside.mock.calls).toEqual([["https://example.org/"]]);
    expect(open).not.toHaveBeenCalled();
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

  it.each([
    ["moves its block down", (b: OpenPage) => press(b, "Mod-Shift-ArrowDown"), 1],
    ["presses Enter before its words", (b: OpenPage) => press(b, "Enter"), 1],
  ])("is put on its words when somebody %s while the address is typed", async (_, change, at) => {
    const { a, b, sync } = await linking(["read the docs today please", "second", "third"], 0);
    await userEvent.keyboard("exam");
    caretAt(b, [0, 2], [0, 2], { focus: false });
    expect(change(b)).toBe(true);
    sync();
    // The field is still there, and takes the rest of the address.
    expect(await field()).toHaveFocus();
    await userEvent.keyboard("ple.org{Enter}");
    sync();
    for (const page of [a, b]) {
      expect(page.editor.state.doc.textContent).not.toMatch(/exam|ple\.org/);
      expect(pieces(page, at).filter((piece) => piece.startsWith("link:"))).toEqual(["link:docs"]);
    }
    expect(a.editor.state.doc.child(at).textContent).toMatch(/the docs today please$/);
    expect(dialog()).toBeNull();
    expect(a.editor.view.hasFocus()).toBe(true);
  });

  it("keeps its field open and says so when somebody took its text away, and writes nothing", async () => {
    const { a, b, sync } = await linking(["read the docs", "second"], 0);
    await userEvent.keyboard("exam");
    caretAt(b, [0, 8], [0, 13], { focus: false });
    deleteMarked(b);
    sync();
    const open = within(screen.getByRole("dialog", { name: "Link" }));
    expect(open.getByRole("status")).toHaveTextContent("The text for this link is gone.");
    expect(open.getByRole("button", { name: "Apply" })).toHaveAttribute("aria-disabled", "true");
    // The letters of the address go on into the field, and Enter puts them nowhere.
    expect(await field()).toHaveFocus();
    await userEvent.keyboard("ple.org{Enter}");
    expect(await field()).toHaveValue("example.org");
    await userEvent.click(open.getByRole("button", { name: "Apply" }));
    expect(dialog()).not.toBeNull();
    sync();
    for (const page of [a, b]) expect(shown(page)).toEqual(["read the", "second"]);
  });

  it.each(["{Escape}", "Cancel"])(
    "whose text is gone is closed by %s, which leaves a caret in the text and nothing marked",
    async (how) => {
      const { a, b, sync } = await linking(["read the docs", "second"], 0);
      caretAt(b, [0, 8], [0, 13], { focus: false });
      deleteMarked(b);
      sync();
      // Whatever is marked in the text by now, it is not what the field was opened for.
      caretAt(a, [1, 0], [1, 6], { focus: false });
      expect(await field()).toHaveFocus();
      if (how === "Cancel") await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
      else await userEvent.keyboard(how);
      expect(dialog()).toBeNull();
      expect(a.editor.view.hasFocus()).toBe(true);
      expect(a.editor.state.selection.empty).toBe(true);
      typeText(a, "!");
      expect(shown(a)).toEqual(["read the", "second!"]);
    },
  );

  it("takes its text back when that comes back, and is put on it", async () => {
    const { a, b, sync } = await linking(["read the docs", "second"], 0);
    caretAt(b, [0, 8], [0, 13], { focus: false });
    deleteMarked(b);
    sync();
    expect(screen.getByRole("status")).toHaveTextContent("The text for this link is gone.");
    act(() => {
      b.editor.commands.undo();
    });
    sync();
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
    await userEvent.keyboard("example.org{Enter}");
    sync();
    for (const page of [a, b]) expect(pieces(page)).toEqual(["read the ", "link:docs"]);
  });

  it("leaves a caret when its page may no longer be changed while the address is typed", async () => {
    const page = marked(["read the docs"], [0, 9], [0, 13]);
    press(page, "Mod-k");
    await field();
    act(() => page.editor.setEditable(false));
    expect(dialog()).toBeNull();
    expect(page.editor.state.selection.empty).toBe(true);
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
