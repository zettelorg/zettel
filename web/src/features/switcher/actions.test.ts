import { describe, expect, it } from "vitest";

import {
  isOffer,
  matchingActions,
  newNamed,
  otherWords,
  readText,
  type Action,
  type ActionKey,
  type Offer,
} from "./actions";

const all: Action[] = [
  { id: "new_page", label: "New page", words: otherWords.new_page, run: () => undefined },
  {
    id: "settings",
    label: "Settings and members",
    words: otherWords.settings,
    run: () => undefined,
  },
  { id: "trash", label: "Trash", words: otherWords.trash, run: () => undefined },
  { id: "theme", label: "Dark theme", words: otherWords.theme, run: () => undefined },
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
    const light: Action[] = [
      { id: "theme", label: "Light theme", words: otherWords.theme, run: () => undefined },
    ];
    expect(matchingActions(readText("light"), light)).toHaveLength(1);
  });
});

describe("the entries that make a page of what was typed", () => {
  const places = (made: string[]): Offer[] => [
    { id: "new_named_here", place: "“Kitchen”", make: (title) => made.push(`here: ${title}`) },
    { id: "new_named", place: "Private", make: (title) => made.push(`home: ${title}`) },
  ];

  it.each([
    ["Budget 2027", "Budget 2027"],
    ["  spaces around  ", "spaces around"],
  ])("for %o: one for each place, which it names", (text, title) => {
    const made: string[] = [];
    const entries = newNamed(readText(text), places(made));
    expect(entries.map(({ label }) => label)).toEqual([
      `New page “${title}” in “Kitchen”`,
      `New page “${title}” in Private`,
    ]);
    for (const entry of entries) entry.run();
    expect(made).toEqual([`here: ${title}`, `home: ${title}`]);
  });

  it.each(["", "> new", ">"])("for %o: none", (text) => {
    expect(newNamed(readText(text), places([]))).toEqual([]);
  });

  it("are not there for a reader who may write nowhere", () => {
    expect(newNamed(readText("Budget"), [])).toEqual([]);
  });

  it("are told from what was found", () => {
    const keys: ActionKey[] = ["new_named_here", "new_named", "new_page", "workspace:new_named"];
    expect(keys.map(isOffer)).toEqual([true, true, false, false]);
  });
});
