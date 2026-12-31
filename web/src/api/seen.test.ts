import { describe, expect, expectTypeOf, it } from "vitest";

import { testId } from "@/test/ids";

import type { RequestInput } from "./request";
import { sayMove, valueAfter } from "./rows";
import { seen } from "./seen";
import type { ChangeValues, Property, RowsGroup } from "./types";

type W = "/api/workspaces/{workspace_id}";

const property = (kind: Property["kind"]): Property => ({
  id: testId("PropertyId", 1),
  name: "Status",
  kind,
  home: "database",
});
const group = (key: string): RowsGroup => ({
  group: key,
  value: key === "none" ? "" : key,
  name: key,
  count: 1,
  next: null,
});
const { id } = property("select");

describe("a request that puts something in the place of something else", () => {
  it("is none before it says what was there", () => {
    type Values = RequestInput<`PATCH ${W}/pages/{page_id}/properties`>["body"];
    type Move = RequestInput<`PATCH ${W}/databases/{page_id}/rows/{row_page_id}`>["body"];
    type Named = RequestInput<`PATCH ${W}/properties/{property_id}`>["body"];
    type Option = RequestInput<`PATCH ${W}/properties/{property_id}/options/{option_id}`>["body"];
    expectTypeOf<{ values: { a: string } }>().not.toExtend<Values>();
    expectTypeOf<{ values: { a: string }; expected: { a: string } }>().toExtend<Values>();
    expectTypeOf<{ add: { a: string[] } }>().toExtend<Values>();
    expectTypeOf<{ values: { a: string } }>().not.toExtend<Move>();
    expectTypeOf<{ position: "last" }>().toExtend<Move>();
    expectTypeOf<Record<"name", NonNullable<Named>["name"] & string>>().not.toExtend<Named>();
    expectTypeOf<{ color: "rose" }>().not.toExtend<Option>();
    expectTypeOf<{ color: "rose"; expected_color: "grey" }>().toExtend<Option>();
  });

  it("is not made of one that says it of only some of the values", () => {
    const some = { values: { a: 1, b: 2 }, expected: { a: 0 } };
    expect(() => seen(some)).toThrow("nobody has seen");
    const added: ChangeValues = { add: { a: ["x"] } };
    expect(seen(added)).toEqual(added);
  });
});

describe("a card that goes into another column", () => {
  it("replaces the value that its person saw", () => {
    const to = { property: property("select"), group: group("done"), seen: "todo" };
    expect(sayMove(to, group("todo"), { to: "first" })).toEqual({
      values: { [id]: "done" },
      expected: { [id]: "todo" },
      position: "first",
    });
  });

  it("is of nobody any more only if they are the people that its person saw", () => {
    const to = { property: property("person"), group: group("none"), seen: ["ana", "ben"] };
    expect(sayMove(to, group("ana"), null)).toEqual({
      values: { [id]: "" },
      expected: { [id]: ["ana", "ben"] },
    });
  });

  it("says what the next move replaces", () => {
    const to = { property: property("person"), group: group("cy"), seen: ["ana", "ben"] };
    expect(valueAfter(to, group("ana"))).toEqual(["ben", "cy"]);
    expect(valueAfter({ ...to, group: group("none") }, group("ana"))).toBe("");
  });
});
