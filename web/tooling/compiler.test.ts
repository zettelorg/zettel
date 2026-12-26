import { describe, expect, it } from "vitest";

import { compileErrors } from "./compile";

const NOT_ASSIGNABLE = 2322;
const WRONG_ARGUMENT = 2345;

describe("branded ids", () => {
  // A second brand, written exactly as ts-rs writes one.
  const prelude = `
    import { parseId } from "./api/boundary";
    import type { WorkspaceId, WorkspaceSummary } from "./api/types";
    type NobodyId = { "__brand": "NobodyId" } & string;
    declare const workspace: WorkspaceSummary;
    declare const nobody: NobodyId;
    declare function openWorkspace(id: WorkspaceId): void;
  `;

  it.each([
    ["an id from a response", "openWorkspace(workspace.id);"],
    [
      "a parsed id, once checked for null",
      `const id = parseId("WorkspaceId", "x"); if (id) openWorkspace(id);`,
    ],
    ["an id where any string will do", "export const text: string = workspace.id;"],
  ])("accept %s", (_what, code) => {
    expect(compileErrors(prelude + code)).toEqual([]);
  });

  it.each([
    ["another brand", "openWorkspace(nobody);", WRONG_ARGUMENT],
    ["a plain string", `openWorkspace("0190b2f0-7c3a-7e4b-9a51-0242ac120002");`, WRONG_ARGUMENT],
    [
      "a parsed id not checked for null",
      `openWorkspace(parseId("WorkspaceId", "x"));`,
      WRONG_ARGUMENT,
    ],
    ["another brand in a variable", "export const id: WorkspaceId = nobody;", NOT_ASSIGNABLE],
    ["a brand no id has", `parseId("NobodyId", "x");`, WRONG_ARGUMENT],
  ])("refuse %s", (_what, code, error) => {
    expect(compileErrors(prelude + code)).toEqual([error]);
  });
});

describe("getJson", () => {
  const prelude = `import { getJson } from "./api/client"; import type { Info } from "./api/types";`;

  it("answers with the route's own type", () => {
    const code = `export const info: Promise<Info> = getJson("/api/info");`;
    expect(compileErrors(prelude + code)).toEqual([]);
  });

  it("refuses a response type of the caller's own and an unknown path", () => {
    expect(compileErrors(`${prelude} void getJson<{ mine: string }>("/api/info");`)).toEqual([
      2344,
    ]);
    expect(compileErrors(`${prelude} void getJson("/api/nope");`)).toEqual([WRONG_ARGUMENT]);
  });
});

describe("tsconfig strictness", () => {
  it.each([
    ["exactOptionalPropertyTypes", "export const a: { b?: string } = { b: undefined };", 2375],
    [
      "noPropertyAccessFromIndexSignature",
      "declare const a: Record<string, string>; export const b = a.typo;",
      4111,
    ],
    ["erasableSyntaxOnly", "export enum A { B }", 1294],
    [
      "noUncheckedIndexedAccess",
      "declare const a: string[]; export const b: string = a[0];",
      NOT_ASSIGNABLE,
    ],
    ["allowUnreachableCode", "export function f() { return 1; f(); }", 7027],
    ["allowUnusedLabels", "a: for (const b of [1]) { void b; }", 7028],
  ])("%s is on", (_option, code, error) => {
    expect(compileErrors(`${code} export {};`)).toEqual([error]);
  });
});
