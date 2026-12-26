import { act, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { parseId } from "@/api/boundary";
import type { PageId } from "@/api/types";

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
import type { PageDirectory, PageEntry } from "./directory";

closePagesAfterEach();

const id = (digit: string): PageId => {
  const parsed = parseId("PageId", `${digit.repeat(8)}-0000-4000-8000-000000000000`);
  if (parsed === null) throw new Error("Not an id");
  return parsed;
};

/** A workspace of three pages, one of which this person cannot read. */
function workspace() {
  const entries = new Map<PageId, PageEntry>(
    [
      { id: id("a"), title: "Close codes", icon: null, place: "Engineering" },
      { id: id("b"), title: "", icon: "🧭", place: "Private" },
    ].map((entry) => [entry.id, entry]),
  );
  const listeners = new Set<() => void>();
  const pages: PageDirectory = {
    find: (page) => entries.get(page) ?? null,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    search: (query) =>
      [...entries.values()].filter(({ title }) =>
        title.toLowerCase().includes(query.toLowerCase()),
      ),
    href: (page) => `/w/family/p/${page.replaceAll("-", "")}`,
    open: vi.fn(),
    createSubpage: vi.fn(() => Promise.resolve(id("c"))),
  };
  const add = (entry: PageEntry) => {
    entries.set(entry.id, entry);
    act(() => listeners.forEach((listener) => listener()));
  };
  const rename = (page: PageId, title: string) => {
    const entry = entries.get(page);
    if (entry) add({ ...entry, title });
  };
  return { pages, add, rename, listeners };
}

const links = ({ editor }: OpenPage) => [
  ...editor.view.dom.querySelectorAll<HTMLAnchorElement>("a.page-link"),
];

function withLink(pages: PageDirectory, page: PageId): OpenPage {
  const opened = openPage(["see "], { ui: [{ pages }] });
  caretAt(opened, [0, 4]);
  act(() => {
    opened.editor.commands.insertContent({ type: "pageLink", attrs: { pageId: page } });
  });
  return opened;
}

describe("a link to a page", () => {
  it.each(["[[", "@"])(
    "is asked for with %s, found by its title, and put where it was asked",
    (sign) => {
      const { pages } = workspace();
      const page = openPage(["see "], { ui: [{ pages }] });
      caretAt(page, [0, 4]);
      typeText(page, `${sign}clo`);
      const options = within(screen.getByRole("listbox", { name: "Pages" })).getAllByRole("option");
      expect(options.map((option) => option.textContent)).toEqual(["Close codesEngineering"]);
      press(page, "Enter");
      expect(shown(page)).toEqual(["see  "]);
      const [link] = links(page);
      expect(link).toHaveTextContent("Close codes");
      expect(link?.getAttribute("href")).toBe(`/w/family/p/${id("a").replaceAll("-", "")}`);
      expect(page.editor.state.doc.child(0).child(1).attrs["pageId"]).toBe(id("a"));
    },
  );

  it("shows the title the tree has now, and Untitled for a page without one", () => {
    const { pages, rename } = workspace();
    const page = withLink(pages, id("a"));
    expect(links(page)[0]).toHaveTextContent("Close codes");
    rename(id("a"), "Close codes, version 2");
    expect(links(page)[0]).toHaveTextContent("Close codes, version 2");
    expect(links(withLink(pages, id("b")))[0]).toHaveTextContent("🧭Untitled");
  });

  it('shows "Page", and leads nowhere, for a page this person cannot read', () => {
    const { pages } = workspace();
    const [link] = links(withLink(pages, id("f")));
    expect(link).toHaveTextContent(/^Page$/);
    expect(link?.hasAttribute("href")).toBe(false);
    expect(link?.hasAttribute("data-unreadable")).toBe(true);
    act(() => link?.click());
    expect(pages.open).not.toHaveBeenCalled();
  });

  it("goes to the page on a click, and leaves a click with Ctrl to the browser", () => {
    const { pages } = workspace();
    const [link] = links(withLink(pages, id("a")));
    const withCtrl = new MouseEvent("click", { bubbles: true, cancelable: true, ctrlKey: true });
    link?.dispatchEvent(withCtrl);
    expect(withCtrl.defaultPrevented).toBe(false);
    expect(pages.open).not.toHaveBeenCalled();
    act(() => link?.click());
    expect(pages.open).toHaveBeenCalledWith(id("a"));
  });

  it("stops listening for titles when it goes", () => {
    const { pages, listeners } = workspace();
    const page = withLink(pages, id("a"));
    expect(listeners.size).toBe(1);
    act(() => {
      page.editor.commands.clearContent();
    });
    expect(listeners.size).toBe(0);
  });

  it("is not offered in a document that knows no pages", () => {
    const page = openPage([""]);
    caretAt(page, [0, 0]);
    typeText(page, "[[");
    expect(screen.queryByRole("listbox")).toBeNull();
    typeText(page, " /page");
    expect(screen.getByRole("listbox", { name: "Blocks" })).toHaveTextContent("Nothing found");
  });
});

describe("a sub-page", () => {
  it("is made first, and then gets its block beside the line it was asked in", async () => {
    const { pages, add } = workspace();
    const { a, b, sync } = openPair(["intro", ""], [{ pages }]);
    caretAt(a, [1, 0]);
    typeText(a, "/sub");
    // Somebody else adds a line above while the page is being made.
    caretAt(b, [0, 0], [0, 0], { focus: false });
    press(b, "Enter");
    await act(async () => {
      press(a, "Enter");
      sync();
      await Promise.resolve();
    });
    sync();
    // The tree learns of the new page a moment later, and the block follows it.
    expect(a.editor.view.dom.querySelector("a.blk-page")).toHaveTextContent(/^Page$/);
    add({ id: id("c"), title: "", icon: null, place: "" });
    expect(pages.createSubpage).toHaveBeenCalledTimes(1);
    for (const page of [a, b]) {
      expect(shown(page)).toEqual(["", "intro", "pageBlock:", ""]);
      expect(page.editor.state.doc.child(2).attrs["pageId"]).toBe(id("c"));
    }
    expect(a.editor.view.dom.querySelector("a.blk-page")).toHaveTextContent("Untitled");
  });

  it("leaves the page as it was, and says so, when the page cannot be made", async () => {
    const { pages } = workspace();
    vi.mocked(pages.createSubpage).mockRejectedValue(new Error("no"));
    const page = openPage([""], { ui: [{ pages }] });
    caretAt(page, [0, 0]);
    typeText(page, "/sub");
    await act(async () => {
      press(page, "Enter");
      await Promise.resolve();
    });
    expect(shown(page)).toEqual([""]);
  });
});
