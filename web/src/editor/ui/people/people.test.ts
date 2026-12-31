import { act, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import type { PageDirectory } from "../pages/directory";
import { caretAt, closePagesAfterEach, openPage, press, shown, typeText } from "../testing";
import type { PersonEntry } from "./directory";

closePagesAfterEach();

const ben: PersonEntry = { id: testId("UserId", 2), name: "Ben", hint: "ben@example.org" };

/** A workspace with one page and with Ben, whose name can change. */
function workspace() {
  const listeners = new Set<() => void>();
  const people = [{ ...ben }];
  const pages: PageDirectory = {
    find: () => null,
    subscribe: () => () => undefined,
    search: () => [{ id: testId("PageId", 5), title: "Benches", icon: null, place: "Garden" }],
    href: () => "",
    open: () => undefined,
    createSubpage: () => Promise.reject(new Error("not here")),
    people: {
      find: (id) => people.find((person) => person.id === id)?.name ?? null,
      subscribe: (listener) => {
        listeners.add(listener);
        return () => listeners.delete(listener);
      },
      search: (query) =>
        people.filter(({ name }) => name.toLowerCase().startsWith(query.toLowerCase())),
    },
  };
  const rename = (name: string | null) => {
    people.splice(0, 1, ...(name === null ? [] : [{ ...ben, name }]));
    act(() => listeners.forEach((listener) => listener()));
  };
  return { pages, rename, listeners };
}

const mention = () => document.querySelector(".mention");

describe("the menu behind @", () => {
  it("offers people first and pages after them, and [[ pages alone", () => {
    const page = openPage([""], { ui: [{ pages: workspace().pages }] });
    caretAt(page, [0, 0]);
    typeText(page, "@be");
    const list = within(screen.getByRole("listbox", { name: "People and pages" }));
    expect(list.getAllByRole("option").map((option) => option.textContent)).toEqual([
      "@Benben@example.org",
      "BenchesGarden",
    ]);
    press(page, "Escape");
    typeText(page, " [[be");
    const pages = within(screen.getByRole("listbox", { name: "Pages" }));
    expect(pages.getAllByRole("option")).toHaveLength(1);
  });

  it("mentions a person also when they have left while the menu was open, and never makes a page of them", () => {
    const { pages, rename } = workspace();
    const page = openPage([""], { ui: [{ pages }] });
    caretAt(page, [0, 0]);
    typeText(page, "@be");
    rename(null);
    press(page, "Enter");
    const [piece] = page.editor.state.doc.child(0).children;
    expect(piece?.type.name).toBe("mention");
    expect(document.querySelector(".page-link")).toBeNull();
  });

  it("puts a mention with an id of its own, which one undo takes back", () => {
    const page = openPage([""], { ui: [{ pages: workspace().pages }] });
    caretAt(page, [0, 0]);
    typeText(page, "ask @be");
    press(page, "Enter");
    typeText(page, "and @be");
    press(page, "Enter");
    const mentions: { id: unknown; user: unknown }[] = page.editor.state.doc
      .child(0)
      .children.filter(({ type }) => type.name === "mention")
      .map(({ attrs }: { attrs: Readonly<Record<string, unknown>> }) => ({
        id: attrs["id"],
        user: attrs["userId"],
      }));
    expect(mentions.map(({ user }) => user)).toEqual([ben.id, ben.id]);
    expect(new Set(mentions.map(({ id }) => id)).size).toBe(2);
    press(page, "Mod-z");
    expect(shown(page)[0]).toContain("and @be");
  });
});

describe("a mention in the text", () => {
  it("has the name of today, and none that its reader may not know", () => {
    const { pages, rename, listeners } = workspace();
    const page = openPage([""], { ui: [{ pages }] });
    caretAt(page, [0, 0]);
    typeText(page, "@be");
    press(page, "Enter");
    expect(mention()).toHaveTextContent("@Ben");
    expect(mention()?.querySelector("bdi")).toHaveTextContent("Ben");
    rename("Benedikt");
    expect(mention()).toHaveTextContent("@Benedikt");
    rename(null);
    expect(mention()).toHaveTextContent("@somebody");
    act(() => void page.editor.commands.clearContent(true));
    expect(listeners.size).toBe(0);
  });
});
