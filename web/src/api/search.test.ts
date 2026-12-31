import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { parseText } from "./boundary";
import { limits } from "./limits";
import { sayFilters, type SearchFilter } from "./search";
import type { Day } from "./types";

const now = Date.parse("2026-12-26T00:30:00Z");
const day = (text: string): Day => {
  const read = parseText("Day", text);
  if (read === null) throw new Error(text);
  return read;
};
const page_id = testId("PageId", 1);
const [one, other] = [testId("TagId", 2), testId("TagId", 3)];

const nothing = {
  below_page_ids: [],
  space_ids: [],
  tag_ids: [],
  tags: [],
  created_by_ids: [],
  created_by: [],
  title_only: false,
};

describe("the filters in the words of a request", () => {
  it.each<[string, SearchFilter[], object]>([
    ["none", [], {}],
    [
      "each kind in its list",
      [
        { filter: "below", page_id },
        { filter: "tag", tag_id: one },
        { filter: "title_only" },
        { filter: "tag", tag_id: other },
      ],
      { below_page_ids: [page_id], tag_ids: [one, other], title_only: true },
    ],
    // Nobody has edited anything tomorrow, so there is no last day, and no clock to be behind.
    ["today", [{ filter: "edited", within: { range: "today" } }], { edited_from: "2026-12-26" }],
    [
      "the last days, today being one of them",
      [{ filter: "created", within: { range: "last_days", days: 7 } }],
      { created_from: "2026-12-20" },
    ],
    [
      "two days",
      [
        {
          filter: "edited",
          within: { range: "between", from: day("2026-01-01"), to: day("2026-01-31") },
        },
      ],
      { edited_from: "2026-01-01", edited_to: "2026-01-31" },
    ],
    [
      "the last of two spans",
      [
        { filter: "edited", within: { range: "last_days", days: 365 } },
        { filter: "edited", within: { range: "today" } },
      ],
      { edited_from: "2026-12-26" },
    ],
  ])("%s", (_what, filters, said) => {
    expect(sayFilters(filters, now)).toEqual({ ...nothing, ...said });
  });

  it("names no more things than the server takes", () => {
    const many = Array.from({ length: 25 }, (_, n): SearchFilter => ({
      filter: "tag",
      tag_id: testId("TagId", n + 1),
    }));
    expect(sayFilters(many, now).tag_ids).toHaveLength(limits.search_named);
  });
});
