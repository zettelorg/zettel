import { describe, expect, it } from "vitest";

import type { RecentPage } from "@/api/types";
import { testId, testTime } from "@/test/ids";

import { KEPT, visited } from "./visits";

const at = (minute: number) => testTime(`2026-12-25T12:${String(minute).padStart(2, "0")}:00Z`);
const visit = (n: number, minute: number, score_milli = 1000): RecentPage => ({
  page_id: testId("PageId", n),
  visited_at: at(minute),
  score_milli,
});

describe("a page the person opens here", () => {
  it("goes to the top of the recent pages, counted once more", () => {
    const list = visited([visit(1, 5), visit(2, 4, 2500)], testId("PageId", 2), at(9));
    expect(list).toEqual([visit(2, 9, 3500), visit(1, 5)]);
  });

  it("is listed when it was not there", () => {
    expect(visited([visit(1, 5)], testId("PageId", 3), at(9))).toEqual([visit(3, 9), visit(1, 5)]);
    expect(visited(undefined, testId("PageId", 3), at(9))).toEqual([visit(3, 9)]);
  });

  it("is not counted again while it is the page opened last", () => {
    const list = [visit(1, 5)];
    expect(visited(list, testId("PageId", 1), at(9))).toBe(list);
  });

  it("keeps as many as the server sends", () => {
    const many = Array.from({ length: KEPT }, (_, n) => visit(n + 1, 0));
    const list = visited(many, testId("PageId", 999), at(9));
    expect(list).toHaveLength(KEPT);
    expect(list[0]?.page_id).toBe(testId("PageId", 999));
    expect(list.at(-1)?.page_id).toBe(testId("PageId", KEPT - 1));
  });
});
