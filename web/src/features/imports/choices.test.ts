import { describe, expect, it } from "vitest";

import { eraseStored, writeStored } from "@/lib/storage";
import { testId, testTime } from "@/test/ids";

import { forgetChoices, noChoices, readChoices, writeChoices, type Choices } from "./choices";

const one = testId("ImportId", 4);
const other = testId("ImportId", 5);
/** Until when the server keeps the upload: a week from the day of these tests. */
const until = testTime("2027-01-02T10:00:00Z");
const before = Date.parse("2026-12-26T10:00:00Z");
const chosen: Choices = {
  unticked: ["todo", "كتاب"],
  unlinked: "leave",
  parent: { in: "page", page_id: testId("PageId", 7) },
  folder: "go_on",
};

describe("what was chosen for an import", () => {
  it("is what is chosen before anybody has, until somebody does", () => {
    expect(readChoices(one)).toEqual(noChoices);
    expect(noChoices).toEqual({ unticked: [], unlinked: "append", parent: null, folder: null });
  });

  it("is kept in this browser as it was chosen, a space as well as a page", () => {
    writeChoices(one, chosen, until);
    expect(readChoices(one)).toEqual(chosen);
    const space = { in: "space", space_id: testId("SpaceId", 2) } as const;
    writeChoices(one, { ...chosen, parent: space }, until);
    expect(readChoices(one).parent).toEqual(space);
  });

  it("is kept for each import by itself: one that waits in another workspace keeps its own", () => {
    writeChoices(one, chosen, until);
    expect(readChoices(other)).toEqual(noChoices);
    writeChoices(other, { ...noChoices, unticked: ["recipe"] }, until);
    expect(readChoices(one)).toEqual(chosen);
    expect(readChoices(other).unticked).toEqual(["recipe"]);
  });

  it("goes when the import is over, and stays when another one is", () => {
    writeChoices(one, chosen, until);
    writeChoices(other, chosen, until);
    forgetChoices([other], before);
    expect(readChoices(one)).toEqual(chosen);
    expect(readChoices(other)).toEqual(noChoices);
    forgetChoices([one], before);
    expect(readChoices(one)).toEqual(noChoices);
  });

  it("goes once the server has dropped the upload, whichever import is looked at then", () => {
    writeChoices(one, chosen, until);
    forgetChoices([], Date.parse(until) - 1);
    expect(readChoices(one)).toEqual(chosen);
    forgetChoices([], Date.parse(until) + 1);
    expect(readChoices(one)).toEqual(noChoices);
  });

  it("goes with everything else of the person when they sign out", () => {
    writeChoices(one, chosen, until);
    eraseStored();
    expect(readChoices(one)).toEqual(noChoices);
  });

  it.each([
    ["no JSON", "{"],
    ["no object", "7"],
    ["of no import", JSON.stringify({ unticked: ["a"] })],
    ["without the day it goes", JSON.stringify({ [one]: { unticked: ["a"] } })],
  ])("is nothing when what is kept is %s", (_what, text) => {
    writeStored("import-choices", text);
    expect(readChoices(one)).toEqual(noChoices);
  });

  it("takes of what is kept only what can be so: names that are text, a place that has an id", () => {
    writeStored(
      "import-choices",
      JSON.stringify({
        [one]: {
          until: Date.parse(until),
          unticked: ["todo", 7, null],
          unlinked: "everything",
          parent: { in: "page", id: "not an id" },
          folder: "both",
        },
      }),
    );
    expect(readChoices(one)).toEqual({ ...noChoices, unticked: ["todo"] });
  });
});
