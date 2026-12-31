import { describe, expect, it } from "vitest";

import type { Property, PropertyKind } from "@/api/types";
import { testId } from "@/test/ids";

import { plainText } from "./format";
import { numbers } from "./numbers";
import { readOneDay, readTitle, readValue } from "./read";

const known = {
  people: [
    { user_id: testId("UserId", 1), display_name: "Ana Lima" },
    { user_id: testId("UserId", 2), display_name: "Smith, Ann" },
  ],
  tags: [{ id: testId("TagId", 1), name: "Garden", color: "green" as const }],
};
const option = (n: number, name: string) => ({
  id: testId("OptionId", n),
  name,
  color: "blue" as const,
});
const property = (kind: PropertyKind): Property => ({
  id: testId("PropertyId", 1),
  name: "It",
  kind,
  home: "database",
  options: [option(1, "To do"), option(2, "Salt, pepper"), option(3, "Done")],
});
const read = (kind: PropertyKind, text: string) => readValue(text, property(kind), known);
/** What a text says, as it is written for a spreadsheet, or why it says nothing. */
const said = (kind: PropertyKind, text: string) => {
  const answer = read(kind, text);
  return answer.is === "value" ? plainText(answer.value) : answer;
};

describe("a number as people write it", () => {
  it.each([
    ["2.5", 2.5],
    ["-3", -3],
    ["1,234.5", 1234.5],
    ["1.234,5", 1234.5],
    ["1,234,567", 1_234_567],
    ["€ 12.50", 12.5],
    ["40 %", 40],
    ["1e3", 1000],
    ["1 234", 1234],
    ["-€5", -5],
    ["12,50 €", 12.5],
    ["EUR 1.234,50", 1234.5],
    ["\u22125", -5],
    ["(5)", -5],
    ["(1,234.50)", -1234.5],
    ["(€5)", -5],
    ["Room 12", null],
    ["12 rooms", null],
    ["1 2", null],
    ["12a4", null],
    ["", null],
    ["-", null],
  ])("reads %j", (text, number) => expect(numbers.read(text)).toBe(number));
});

describe("a date as people write it", () => {
  it.each([
    ["2026-05-01", "2026-05-01"],
    ["2026-05-01 14:30:00", "2026-05-01"],
    ["1.5.2026", "2026-05-01"],
    ["2026-02-30", null],
    ["soon", null],
  ])("reads %j", (text, day) => expect(readOneDay(text)).toBe(day));

  it.each([
    "2026-05-01 - 2026-05-03",
    "2026-05-01 – 2026-05-03",
    "2026-05-01—2026-05-03",
    "2026-05-01 to 2026-05-03",
    "2026-05-01 09:00 - 2026-05-03 17:30",
    "2026-05-01T09:00:00Z/2026-05-03T17:30:00.5+02:00",
    "1.5.2026 - 3.5.2026",
  ])("reads both days of %j", (text) => expect(said("date", text)).toBe("2026-05-01/2026-05-03"));

  it("loses nothing of what stands behind a day", () => {
    expect(read("date", "2026-05-01 or later").is).toBe("wrong");
    expect(readOneDay("2026-05-01 2:30 PM")).toBe("2026-05-01");
  });

  it("reads several days, whichever of the two comes first", () => {
    expect(said("date", "2026-05-03/2026-05-01")).toBe("2026-05-01/2026-05-03");
    expect(said("date", "1.5.2026 – 3.5.2026")).toBe("2026-05-01/2026-05-03");
    expect(said("date", "2026-05-01/2026-05-01")).toBe("2026-05-01");
  });
});

describe("a text for a property", () => {
  it.each<[PropertyKind, string, string]>([
    ["text", "  two words ", "two words"],
    ["checkbox", "yes", "TRUE"],
    ["checkbox", "", "FALSE"],
    ["select", "to DO", "To do"],
    ["multi_select", "Salt, pepper", '"Salt, pepper"'],
    ["multi_select", 'Done, "Salt, pepper"', 'Done, "Salt, pepper"'],
    ["person", 'ana lima, "Smith, Ann"', 'Ana Lima, "Smith, Ann"'],
    ["multi_select", "Done, To do", "Done, To do"],
    ["person", "ana lima", "Ana Lima"],
    ["tags", "garden", "Garden"],
    ["url", "example.org/a", "https://example.org/a"],
    ["url", "intranet:8080/wiki", "https://intranet:8080/wiki"],
    ["url", "example.com:8443", "https://example.com:8443"],
    ["url", "tel:112", "tel:112"],
    ["url", "mailto:1@example.org", "mailto:1@example.org"],
    ["number", "", ""],
  ])("as %s reads %j", (kind, text, value) => expect(said(kind, text)).toBe(value));

  it("says which options there are not yet", () => {
    expect(read("multi_select", "Done, Later, later")).toEqual({
      is: "new_options",
      names: ["Later", "later"],
    });
  });

  it("cuts nothing off without a word", () => {
    expect(read("text", "a".repeat(2000)).is).toBe("value");
    expect(read("text", "a".repeat(5000))).toEqual({
      is: "wrong",
      why: "There is room for 2,000 characters, and this has 5,000.",
    });
    expect(readTitle("a".repeat(501)).is).toBe("wrong");
  });

  it.each<[PropertyKind, string]>([
    ["number", "many"],
    ["date", "soon"],
    ["checkbox", "maybe"],
    ["person", "Nobody"],
    ["url", "javascript:alert(1)"],
    ["url", "sms:0049301234567"],
    ["url", "two words"],
    ["relation", "Plan"],
  ])("does not take %j for a %s", (kind, text) => expect(read(kind, text).is).toBe("wrong"));

  it("reads back what it writes for a spreadsheet", () => {
    for (const [kind, text] of [
      ["number", "0.1"],
      ["date", "2026-05-01/2026-05-03"],
      ["checkbox", "TRUE"],
      ["multi_select", "Done, To do"],
    ] as const) {
      expect(said(kind, text)).toBe(text);
    }
  });
});
