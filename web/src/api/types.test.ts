import { describe, expect, it } from "vitest";

import barrel from "./types.ts?raw";

// Only the keys are used; nothing is imported at runtime.
const generated = Object.keys(import.meta.glob("./generated/*.ts")).map((path) =>
  path.replace(/^\.\/generated\//, "").replace(/\.ts$/, ""),
);

describe("api/types barrel", () => {
  it("re-exports every generated type and declares nothing of its own", () => {
    expect(generated.length).toBeGreaterThan(0);
    const code = barrel.replace(/\/\*[^]*?\*\//g, "").trim();
    const expected = generated.map((name) => `export type { ${name} } from "./generated/${name}";`);
    expect(code.split("\n").sort()).toEqual(expected.sort());
  });
});
