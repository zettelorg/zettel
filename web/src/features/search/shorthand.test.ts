import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import type { Named } from "./filters";
import { parseShorthand, type Lookup, type OpenFilter } from "./shorthand";

const among =
  <Id>(known: Record<string, Id>) =>
  (name: string): Named<Id> | null => {
    const found = Object.entries(known).find(([one]) => one.toLowerCase() === name.toLowerCase());
    return found === undefined ? null : { id: found[1], name: found[0] };
  };

const lookup: Lookup = {
  page: among({ "Project X": testId("PageId", 1), Recipes: testId("PageId", 2) }),
  space: among({ Engineering: testId("SpaceId", 1), Private: testId("SpaceId", 2) }),
  tag: among({ recipes: testId("TagId", 1), "meeting notes": testId("TagId", 2) }),
  person: among({
    Ana: testId("UserId", 1),
    "Bob Lee": testId("UserId", 2),
    me: testId("UserId", 1),
  }),
};

const read = (text: string) => {
  const { text: left, chips, open } = parseShorthand(text, lookup);
  const typing = open === null ? null : { kind: open.kind, typed: open.typed };
  return [left, chips.map(({ label }) => label), typing] as const;
};
type Typing = Pick<OpenFilter, "kind" | "typed"> | null;
const none: Typing = null;

describe("filters written into the text", () => {
  it.each<[string, string, string[], Typing]>([
    // Each name, followed by something that says the value is finished.
    ["tag:recipes soup", "soup", ["Tag: recipes"], none],
    ["soup tag:recipes ", "soup ", ["Tag: recipes"], none],
    ["space:engineering deploy", "deploy", ["Space: Engineering"], none],
    ["by:ana budget", "budget", ["By Ana"], none],
    ["by:me budget", "budget", ["By me"], none],
    ["in:recipes soup", "soup", ["In Recipes"], none],
    ["edited:week budget", "budget", ["Edited in the last 7 days"], none],
    ["edited:today x", "x", ["Edited today"], none],
    ["created:2026-12 x", "x", ["Created 2026-12-01 to 2026-12-31"], none],
    ["title:budget", "budget", ["Titles only"], none],
    ["title: budget", "budget", ["Titles only"], none],
    ['title:"annual leave"', '"annual leave"', ["Titles only"], none],
    // The name in any case, and a value of several words in quotes.
    ["TAG:Recipes soup", "soup", ["Tag: recipes"], none],
    ['tag:"meeting notes" agenda', "agenda", ["Tag: meeting notes"], none],
    ['in:"Project X" plan', "plan", ["In Project X"], none],
    ['by:"bob lee"', "", ["By Bob Lee"], none],
    // Several, in the order they were typed, and each once.
    [
      "tag:recipes by:ana edited:month soup",
      "soup",
      ["Tag: recipes", "By Ana", "Edited in the last 30 days"],
      none,
    ],
    ["tag:recipes tag:recipes soup", "soup", ["Tag: recipes"], none],
    ["budget tag:recipes plan", "budget plan", ["Tag: recipes"], none],
    // The last piece is still being typed while nothing follows it: a list is offered for it.
    ["soup tag:rec", "soup ", [], { kind: "tag", typed: "rec" }],
    ["tag:", "", [], { kind: "tag", typed: "" }],
    ["by:", "", [], { kind: "by", typed: "" }],
    ["tag:recipes", "", [], { kind: "tag", typed: "recipes" }],
    ['in:"Project', "", [], { kind: "in", typed: "Project" }],
    ['in:"Project X', "", [], { kind: "in", typed: "Project X" }],
    ["edited:", "", [], { kind: "edited", typed: "" }],
    ["space:eng", "", [], { kind: "space", typed: "eng" }],
    ["tag:recipes edited:we", "", ["Tag: recipes"], { kind: "edited", typed: "we" }],
    // A value that means nothing stays text, word for word.
    ["tag:nothing soup", "tag:nothing soup", [], none],
    ["by:zed budget", "by:zed budget", [], none],
    ["edited:tomorrow x", "edited:tomorrow x", [], none],
    ["tag: soup", "tag: soup", [], none],
    // A name that is no filter's stays text.
    ["note:this", "note:this", [], none],
    ["https://example.org/a b", "https://example.org/a b", [], none],
    ["12:30 lunch", "12:30 lunch", [], none],
    [":tag recipes", ":tag recipes", [], none],
    ["tagged:recipes", "tagged:recipes", [], none],
    // Quotes and a word to leave out are the server's to read.
    ['"annual leave" -draft', '"annual leave" -draft', [], none],
    ['-draft tag:recipes "soup of the day"', '-draft "soup of the day"', ["Tag: recipes"], none],
    ['"tag:recipes"', '"tag:recipes"', [], none],
    ["-tag:recipes x", "-tag:recipes x", [], none],
    // White space is kept as it was typed: a space at the end says that the last word is whole.
    ["soup ", "soup ", [], none],
    ["  two  words ", "  two  words ", [], none],
    ["", "", [], none],
  ])("%o: text %o, filters %o", (text, left, labels, open) => {
    expect(read(text)).toEqual([left, labels, open]);
  });

  it("gives each filter as the server takes it", () => {
    const { chips } = parseShorthand(
      "tag:recipes in:recipes by:ana space:private edited:3d x",
      lookup,
    );
    expect(chips.map(({ filter }) => filter)).toEqual([
      { filter: "tag", tag_id: testId("TagId", 1) },
      { filter: "below", page_id: testId("PageId", 2) },
      { filter: "created_by", user_id: testId("UserId", 1) },
      { filter: "space", space_id: testId("SpaceId", 2) },
      { filter: "edited", within: { range: "last_days", days: 3 } },
    ]);
  });
});

describe("a filter that is still being typed", () => {
  it.each([
    ["soup tag:rec", "tag:rec"],
    ['in:"Project X', 'in:"Project X'],
    ["EDITED:", "EDITED:"],
  ])("in %o is the piece %o, as it was typed", (text, raw) => {
    expect(parseShorthand(text, lookup).open?.raw).toBe(raw);
  });
});
