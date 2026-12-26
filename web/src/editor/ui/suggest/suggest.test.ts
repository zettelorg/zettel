import { screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { parseId } from "@/api/boundary";

import type { PageDirectory, PageEntry } from "../pages/directory";
import { caretAt, closePagesAfterEach, openPage, press, shown, typeText } from "../testing";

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
});
