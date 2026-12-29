import { describe, expect, it } from "vitest";

import barrel from "./types.ts?raw";

// Only the keys are used; nothing is imported at runtime.
const generated = Object.keys(import.meta.glob("./generated/*.ts")).map((path) =>
  path.replace(/^\.\/generated\//, "").replace(/\.ts$/, ""),
);
/** The source of each part of the barrel, by its name: `a-h` has the types from A to H. */
const parts = Object.entries(
  import.meta.glob<string>("./wire/*.ts", { query: "?raw", import: "default", eager: true }),
).map(([path, source]) => ({ name: path.replace(/^\.\/wire\//, "").replace(/\.ts$/, ""), source }));

/** The lines of a module that are not a comment. */
const code = (source: string) =>
  source
    .replace(/\/\*[^]*?\*\//g, "")
    .trim()
    .split("\n");

/** Whether a type belongs in the part of that name. */
function holds(part: string, type: string): boolean {
  const [from = "", to = ""] = part.split("-");
  const letter = type.charAt(0).toLowerCase();
  return from !== "" && from <= letter && letter <= to;
}

describe("api/types barrel", () => {
  it("re-exports every generated type once and declares nothing of its own", () => {
    expect(generated.length).toBeGreaterThan(0);
    const expected = generated.map(
      (name) => `export type { ${name} } from "../generated/${name}";`,
    );
    expect(parts.flatMap((part) => code(part.source)).sort()).toEqual(expected.sort());
    expect(code(barrel)).toEqual(parts.map((part) => `export * from "./wire/${part.name}";`));
  });

  it("has every type in the part that its first letter says", () => {
    for (const part of parts) {
      for (const line of code(part.source)) {
        const name = /^export type \{ (\w+) \}/.exec(line)?.[1] ?? "";
        expect(holds(part.name, name), `${name} in ${part.name}`).toBe(true);
      }
    }
  });
});
