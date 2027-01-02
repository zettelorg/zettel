import { expect, it } from "vitest";

import { testId } from "@/test/ids";

import { few } from "./few";
import type { Line } from "./lines";

const row = (n: number, set = "all"): Line => ({
  is: "row",
  key: `${set}/${n}`,
  set,
  id: testId("PageId", n),
});
const make = (set = "all"): Line => ({ is: "new", key: `${set}/new`, set });
const head = (set: string): Line => ({
  is: "group",
  key: `${set}/group`,
  set,
  group: { group: set, value: "", name: set, count: 1, next: null },
  isFolded: false,
});
const keys = (lines: readonly Line[]) => lines.map(({ key }) => key);
const none = new Set<string>();

it("has all of a short table", () => {
  const lines = [row(1), row(2), make()];
  expect(few(lines, none, 3)).toBe(lines);
});

it("ends with the line for a new row, and has what the person is at", () => {
  const lines = [row(1), row(2), row(3), row(4), row(5), make()];
  expect(keys(few(lines, none, 2))).toEqual(["all/1", "all/2", "all/new"]);
  expect(keys(few(lines, new Set(["all/4"]), 2))).toEqual(["all/1", "all/2", "all/4", "all/new"]);
});

it("does not end with the name of a group alone", () => {
  const lines = [head("a"), row(1, "a"), make("a"), head("b"), row(2, "b"), make("b")];
  expect(keys(few(lines, none, 4))).toEqual(["a/group", "a/1", "a/new"]);
});
