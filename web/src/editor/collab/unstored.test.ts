import { expect, it } from "vitest";

import { Unstored } from "./unstored";

it("keeps what belongs to a change until that is stored, however many come later", () => {
  let changes = 0;
  const list = new Unstored<string>(() => changes);
  list.add("first");
  list.add("also first");
  changes = 1;
  list.add("second");
  changes = 2;
  list.forget(0);
  expect(list.items).toEqual(["first", "also first", "second"]);
  list.forget(1);
  expect(list.items).toEqual(["second"]);
  list.forget(2);
  expect(list.items).toEqual([]);
});
