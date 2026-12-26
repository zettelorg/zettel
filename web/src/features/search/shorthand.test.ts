import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { readRange } from "./dates";
import { matchAmong, type Match } from "./filters";
import type { Lookup } from "./known";
import { parseShorthand } from "./shorthand";

const among =
  <Id>(known: Record<string, Id>) =>
  (name: string): Match<Id> =>
    matchAmong(
      Object.entries(known).map(([one, id]) => ({ id, name: one })),
      name,
    );

const NOW = Date.parse("2026-12-26T10:00:00Z");
const lookup: Lookup = {
  page: among({ "Project X": testId("PageId", 1), Recipes: testId("PageId", 2) }),
  space: among({ Engineering: testId("SpaceId", 1), Private: testId("SpaceId", 2) }),
  tag: among({
    recipes: testId("TagId", 1),
    "meeting notes": testId("TagId", 2),
    "to do": testId("TagId", 3),
    work: testId("TagId", 4),
    workshop: testId("TagId", 5),
  }),
  person: among({
    me: testId("UserId", 1),
    "Bruno Albrecht": testId("UserId", 2),
    "Ana Lima": testId("UserId", 3),
    "Ana Braun": testId("UserId", 4),
  }),
  days: (text) => readRange(text, NOW),
};

/** `|` marks the caret in what was typed, and in what the box holds afterwards. */
function read(marked: string) {
  const caret = marked.includes("|") ? marked.indexOf("|") : marked.length;
  const text = marked.replace("|", "");
  const { box, chips, open, unread, caret: moved } = parseShorthand(text, lookup, caret);
  const shown = marked.includes("|") ? `${box.slice(0, moved)}|${box.slice(moved)}` : box;
  return [
    shown,
    chips.map(({ label }) => label),
    open === null ? null : `${open.kind}:${open.typed}`,
    unread.map(({ kind, typed, why }) => `${kind} ${typed}: ${why}`),
  ] as const;
}

describe("filters written into the text", () => {
  it.each<[string, string, string[]]>([
    // Each name, with something after it that says the value is finished.
    ["tag:recipes soup", "soup", ["Tag: recipes"]],
    ["soup tag:recipes ", "soup ", ["Tag: recipes"]],
    ["space:engineering deploy", "deploy", ["Space: Engineering"]],
    ["by:me budget", "budget", ["By me"]],
    ["in:recipes soup", "soup", ["In Recipes"]],
    ["edited:week budget", "budget", ["Edited in the last 7 days"]],
    ["edited:today x", "x", ["Edited today"]],
    ["edited:yesterday x", "x", ["Edited on 2026-12-25"]],
    ["edited:month x", "x", ["Edited in the last 30 days"]],
    ["edited:2026 x", "x", ["Edited 2026-01-01 to 2026-12-31"]],
    ["created:2026-12 x", "x", ["Created 2026-12-01 to 2026-12-31"]],
    ["title:budget", "budget", ["Titles only"]],
    ["title: budget", "budget", ["Titles only"]],
    ['title:"annual leave"', '"annual leave"', ["Titles only"]],
    ["budget title:plan", "budget plan", ["Titles only"]],
    // The name in any case, and a value of several words in quotes.
    ["TAG:Recipes soup", "soup", ["Tag: recipes"]],
    ['tag:"meeting notes" agenda', "agenda", ["Tag: meeting notes"]],
    ['in:"Project X" plan', "plan", ["In Project X"]],
    ['by:"bruno albrecht"', "", ["By Bruno Albrecht"]],
    ['tag:"to do" x', "x", ["Tag: to do"]],
    // A part of a name that nothing else has is enough.
    ["by:bruno budget", "budget", ["By Bruno Albrecht"]],
    ["tag:meet x", "x", ["Tag: meeting notes"]],
    ["in:proj x", "x", ["In Project X"]],
    // The whole name wins over a longer one that begins the same.
    ["tag:work x", "x", ["Tag: work"]],
    // A name of two words without quotes is read by its first word, and the second stays a word.
    ["tag:to do", "do", ["Tag: to do"]],
    // Several, in the order they were typed, and each once.
    [
      "tag:recipes by:me edited:month soup",
      "soup",
      ["Tag: recipes", "By me", "Edited in the last 30 days"],
    ],
    ["tag:recipes tag:recipes soup", "soup", ["Tag: recipes"]],
    ["budget tag:recipes plan", "budget plan", ["Tag: recipes"]],
    // A name that is no filter's stays text.
    ["note:this", "note:this", []],
    ["https://example.org/a b", "https://example.org/a b", []],
    ["12:30 lunch", "12:30 lunch", []],
    [":tag recipes", ":tag recipes", []],
    ["tagged:recipes x", "tagged:recipes x", []],
    // "title:" in the middle of a sentence is a word of it.
    ["the title: Dune", "the title: Dune", []],
    // Quotes and a word to leave out are the server's to read.
    ['"annual leave" -draft', '"annual leave" -draft', []],
    ['-draft tag:recipes "soup of the day"', '-draft "soup of the day"', ["Tag: recipes"]],
    ['"tag:recipes" x', '"tag:recipes" x', []],
    ["-tag:recipes x", "-tag:recipes x", []],
    // White space is kept as it was typed.
    ["soup ", "soup ", []],
    ["  two  words ", "  two  words ", []],
    ["", "", []],
  ])("%o: the box holds %o, filters %o", (text, box, labels) => {
    expect(read(text)).toEqual([box, labels, null, []]);
  });

  it("gives each filter as the server takes it", () => {
    const text = "tag:recipes in:recipes by:me space:private edited:3d x";
    expect(parseShorthand(text, lookup).chips.map(({ filter }) => filter)).toEqual([
      { filter: "tag", tag_id: testId("TagId", 1) },
      { filter: "below", page_id: testId("PageId", 2) },
      { filter: "created_by", user_id: testId("UserId", 1) },
      { filter: "space", space_id: testId("SpaceId", 2) },
      { filter: "edited", within: { range: "last_days", days: 3 } },
    ]);
  });
});

describe("a filter that is not understood", () => {
  it.each<[string, string]>([
    ["tag:nothing soup", "tag nothing: none"],
    ["by:zed budget", "by zed: none"],
    ["tag: soup", "tag : none"],
    // More than one has it in its name.
    ["by:ana budget", "by ana: several"],
    ["tag:wor x", "tag wor: several"],
    ["edited:tomorrow x", "edited tomorrow: no_days"],
    ["created:foo x", "created foo: no_days"],
  ])("%o stays in the text, word for word, and says why: %o", (text, why) => {
    expect(read(text)).toEqual([text, [], null, [why]]);
  });

  it("is in what is looked for, as words", () => {
    expect(parseShorthand("by:zed budget", lookup).text).toBe("by:zed budget");
  });
});

describe("a filter whose list is still on its way", () => {
  const waiting: Lookup = { ...lookup, tag: () => ({ found: "loading" }) };

  it("is neither a filter nor words: it stays as typed, and nothing may be asked yet", () => {
    const read = parseShorthand("tag:work zebra", waiting);
    expect(read).toMatchObject({ box: "tag:work zebra", chips: [], unread: [], pending: ["tag"] });
    expect(parseShorthand("tag:work zebra", lookup).pending).toEqual([]);
  });

  it("says so when the list could not be had", () => {
    const refused: Lookup = { ...lookup, tag: () => ({ found: "unavailable" }) };
    expect(parseShorthand("tag:work zebra", refused)).toMatchObject({
      box: "tag:work zebra",
      pending: [],
      unread: [{ kind: "tag", typed: "work", why: "unavailable" }],
    });
  });
});

describe("the filter that is being typed", () => {
  it.each<[string, string, string]>([
    // At the end of the text, where most are typed.
    ["soup tag:rec|", "soup tag:rec|", "tag:rec"],
    ["tag:|", "tag:|", "tag:"],
    ["tag:recipes|", "tag:recipes|", "tag:recipes"],
    ['in:"Project|', 'in:"Project|', "in:Project"],
    ['in:"Project X|', 'in:"Project X|', "in:Project X"],
    ["edited:|", "edited:|", "edited:"],
    // In the middle of it, and with words after it.
    ["soup ta|g:rec", "soup ta|g:rec", "tag:rec"],
    ["garden tag:w| plan", "garden tag:w| plan", "tag:w"],
    ["tag:recipes edited:we|", "edited:we|", "edited:we"],
  ])("in %o is where the caret is: %o", (typed, box, open) => {
    const [shown, , opened, unread] = read(typed);
    expect([shown, opened, unread]).toEqual([box, open, []]);
  });

  it("is finished when its quotes are closed, or when the caret has left it", () => {
    expect(read('in:"Project X"|')).toEqual(["|", ["In Project X"], null, []]);
    expect(read("tag:recipes |")).toEqual(["|", ["Tag: recipes"], null, []]);
    expect(read("|tag:recipes x")).toEqual(["|x", ["Tag: recipes"], null, []]);
  });

  it("is not in what is looked for, and says where it stands in the box", () => {
    const read = parseShorthand("garden tag:w plan", lookup, 12);
    expect(read.text).toBe("garden  plan");
    expect(read.open).toEqual({ kind: "tag", typed: "w", raw: "tag:w", at: 7 });
  });
});

describe("the caret, when a filter leaves the text", () => {
  it.each<[string, string]>([
    // Typed between two words: the caret stays between them.
    ["garden tag:work |plan", "garden |plan"],
    ["garden tag:work| plan", "garden tag:work| plan"],
    ["tag:work |garden plan", "|garden plan"],
    // Typed at the end.
    ["garden plan tag:work |", "garden plan |"],
    // The caret was elsewhere: it keeps its place among the words.
    ["gar|den tag:work plan", "gar|den plan"],
    ["garden tag:work pl|an", "garden pl|an"],
    ["title:bud|get", "bud|get"],
    ["a title:|budget", "a |budget"],
  ])("%o becomes %o", (typed, box) => {
    expect(read(typed)[0]).toBe(box);
  });
});
