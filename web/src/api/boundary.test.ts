import { describe, expect, expectTypeOf, it } from "vitest";

import { parseId, type WireIds } from "./boundary";
import source from "./boundary.ts?raw";
import type { WorkspaceId, WorkspaceSummary } from "./types";

const ids = Object.keys(import.meta.glob("./generated/*Id.ts")).map((path) =>
  path.replace(/^\.\/generated\//, "").replace(/\.ts$/, ""),
);

describe("WireIds", () => {
  it("lists every generated id under its own name", () => {
    expect(ids.length).toBeGreaterThan(0);
    const missing = ids.filter((id) => !source.includes(`\n  ${id}: ${id};\n`));
    expect(missing, "add these to WireIds in web/src/api/boundary.ts").toEqual([]);
  });

  it("maps each name to the id with that brand", () => {
    expectTypeOf<{ [Name in keyof WireIds]: WireIds[Name]["__brand"] }>().toEqualTypeOf<{
      [Name in keyof WireIds]: Name;
    }>();
  });
});

describe("parseId", () => {
  const id = "0190b2f0-7c3a-7e4b-9a51-0242ac120002";

  it("accepts a UUID and normalizes its case", () => {
    expect(parseId("WorkspaceId", id)).toBe(id);
    expect(parseId("WorkspaceId", id.toUpperCase())).toBe(id);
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
    expect(parseId("WorkspaceId", raw)).toBeNull();
  });

  it("returns the brand it was asked for, the one responses carry", () => {
    expectTypeOf(parseId("WorkspaceId", id)).toEqualTypeOf<WorkspaceId | null>();
    expectTypeOf<WorkspaceSummary["id"]>().toEqualTypeOf<WorkspaceId>();
  });
});
