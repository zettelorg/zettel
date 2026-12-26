import { describe, expect, it } from "vitest";

import { matchingActions, readText, type Action } from "./actions";

const all: Action[] = [
  { id: "new_page", label: "New page", run: () => undefined },
  { id: "settings", label: "Settings and members", run: () => undefined },
  { id: "trash", label: "Trash", run: () => undefined },
  { id: "theme", label: "Dark theme", run: () => undefined },
];
const ids = (text: string) => matchingActions(readText(text), all).map(({ id }) => id);

describe("what was typed", () => {
  it.each([
    ["", { only: "pages", words: "" }],
    ["  budget  ", { only: "pages", words: "budget" }],
    [">", { only: "actions", words: "" }],
    ["> new", { only: "actions", words: "new" }],
    ["a > b", { only: "pages", words: "a > b" }],
  ])("reads %o", (text, expected) => {
    expect(readText(text)).toEqual({ ...expected, any: expected.words !== "" });
  });
});

describe("the actions that the words match", () => {
  it.each([
    ["new page", ["new_page"]],
    ["NEW", ["new_page"]],
    ["pa ne", ["new_page"]],
    ["dark", ["theme"]],
    ["dark theme", ["theme"]],
    ["light", ["theme"]],
    ["sett", ["settings"]],
    ["members", ["settings"]],
    ["bin", ["trash"]],
    ["tr", ["trash"]],
    // One letter is the start of too many words to mean an action.
    ["n", []],
    ["budget", []],
    ["new budget", []],
    ["", []],
  ])("for %o: %o", (text, expected) => {
    expect(ids(text)).toEqual(expected);
  });

  it.each([
    [">", ["new_page", "settings", "trash", "theme"]],
    ["> ", ["new_page", "settings", "trash", "theme"]],
    [">t", ["trash", "theme"]],
    [">xyz", []],
  ])("shows only actions after a %o", (text, expected) => {
    expect(ids(text)).toEqual(expected);
  });

  it("finds an action by its label, whatever it is called now", () => {
    const light: Action[] = [{ id: "theme", label: "Light theme", run: () => undefined }];
    expect(matchingActions(readText("light"), light)).toHaveLength(1);
  });
});
