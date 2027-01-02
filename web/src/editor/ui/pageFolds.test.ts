import { expect, it } from "vitest";

import { readStored, writeStored } from "@/lib/storage";
import { testId } from "@/test/ids";

import { pageFolds } from "./pageFolds";

const [one, other] = [testId("PageId", 1), testId("PageId", 2)];

it("keeps what this person has folded on each page, until nothing is", () => {
  pageFolds(one).change(["a", "b"], []);
  pageFolds(other).change(["c"], []);
  expect(pageFolds(one).read()).toEqual(["a", "b"]);
  expect(pageFolds(other).read()).toEqual(["c"]);
  pageFolds(one).change([], ["a", "b"]);
  pageFolds(other).change([], ["c"]);
  expect(readStored("folds")).toBeNull();
});

it("keeps them of the pages that were folded last, and no more than that", () => {
  for (let page = 10; page < 260; page += 1) pageFolds(testId("PageId", page)).change(["a"], []);
  expect(pageFolds(testId("PageId", 259)).read()).toEqual(["a"]);
  expect(pageFolds(testId("PageId", 10)).read()).toEqual([]);
});

it.each(["{", "3", '[1, ["x"], ["y", 2], [3, ["a"]]]'])("takes nothing of %s", (kept) => {
  writeStored("folds", kept);
  expect(pageFolds(one).read()).toEqual([]);
});
