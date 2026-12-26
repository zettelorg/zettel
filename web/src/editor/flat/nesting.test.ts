import { expect, it } from "vitest";

import { closeClientsAfterEach, Pair, runAt } from "../fuzz/pair";
import { type } from "../fuzz/client";
import { pageAfter, pageOf, selecting } from "../fuzz/page";
import { block } from "../fuzz/seed";
import { indent, outdent } from "./nesting";

closeClientsAfterEach();

const page = pageOf("a", "b", ">c", "d");

it("takes the children along", () => {
  expect(pageAfter(selecting(page, [1, 0]), indent)).toEqual(["a", ">b", ">>c", "d"]);
  expect(pageAfter(pageOf("a", ">b", ">>c"), outdent)).toBeNull();
  expect(pageAfter(selecting(pageOf("a", ">b", ">>c"), [1, 0]), outdent)).toEqual(["a", "b", ">c"]);
});

it("goes at most one level below the block above, and the first block nowhere", () => {
  expect(pageAfter(page, indent)).toBeNull();
  expect(pageAfter(selecting(page, [2, 0]), indent)).toBeNull();
});

it("shifts every selected block once", () => {
  expect(pageAfter(selecting(page, [1, 0], [3, 1]), indent)).toEqual(["a", ">b", ">>c", ">d"]);
});

it("counts from where a block is shown, not from the gap a merge left", () => {
  expect(pageAfter(selecting(pageOf("a", ">>>>b"), [1, 0]), outdent)).toEqual(["a", "b"]);
});

/** The first design wrote the block again below another parent, which lost the typing. */
it("two people indenting a block while one types in it keep one block and the text", () => {
  const pair = new Pair([block("x", "one"), block("y", "two")], { without: ["mergeGuard"] });
  runAt(pair.a, 1, 0, indent);
  runAt(pair.b, 1, 0, indent);
  type(pair.b, 1, 3, " more");
  expect(pair.merged()).toBe("one | >two more");
});
