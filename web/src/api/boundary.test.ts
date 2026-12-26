import { describe, expect, expectTypeOf, it } from "vitest";

import { parseId, restored } from "./boundary";
import source from "./boundary.ts?raw";
import type { Item, ItemId } from "./types";

const ids = Object.keys(import.meta.glob("./generated/*Id.ts")).map((path) =>
  path.replace(/^\.\/generated\//, "").replace(/\.ts$/, ""),
);

describe("WireIds", () => {
  it("lists every generated id under its own name", () => {
    expect(ids.length).toBeGreaterThan(0);
    const missing = ids.filter((id) => !source.includes(`\n  ${id}: ${id};\n`));
    expect(missing, "add these to WireIds in web/src/api/boundary.ts").toEqual([]);
  });
});

describe("parseId", () => {
  const id = "0190b2f0-7c3a-7e4b-9a51-0242ac120002";

  it("accepts a UUID and normalizes its case", () => {
    expect(parseId("ItemId", id)).toBe(id);
    expect(parseId("ItemId", id.toUpperCase())).toBe(id);
  });

  // The same cases as `an_id_has_exactly_one_form` in `crates/api/src/newtypes.rs`.
  it.each([
    undefined,
    "",
    "42",
    `${id}0`,
    ` ${id}`,
    "../../admin",
    id.replaceAll("-", ""),
    `{${id}}`,
    `urn:uuid:${id}`,
  ])("refuses %j", (raw) => {
    expect(parseId("ItemId", raw)).toBeNull();
  });

  it("returns the brand it was asked for, the one responses carry", () => {
    expectTypeOf(parseId("ItemId", id)).toEqualTypeOf<ItemId | null>();
    expectTypeOf<Item["id"]>().toEqualTypeOf<ItemId>();
  });
});

describe("restored", () => {
  const saved = { timestamp: 1, buster: "v1", clientState: { mutations: [], queries: [] } };

  it("accepts what the query cache saved", () => {
    expect(restored(saved)).toBe(saved);
  });

  it.each([
    undefined,
    null,
    "text",
    {},
    { ...saved, timestamp: "1" },
    { ...saved, buster: undefined },
    { ...saved, clientState: null },
    { ...saved, clientState: { mutations: [] } },
  ])("drops anything else: %j", (other) => {
    expect(restored(other)).toBeNull();
  });
});
