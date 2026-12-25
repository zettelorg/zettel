import { describe, expect, it } from "vitest";

import barrel from "./types.ts?raw";

// Only the keys are used; nothing is imported at runtime.
const generated = Object.keys(import.meta.glob("./generated/*.ts"));

describe("api/types barrel", () => {
  it("re-exports every generated type", () => {
    expect(generated.length).toBeGreaterThan(0);
    const missing = generated
      .map((path) => path.replace(/^\.\/generated\//, "").replace(/\.ts$/, ""))
      .filter((name) => !barrel.includes(`export type * from "./generated/${name}";`));
    expect(missing, "add these to web/src/api/types.ts").toEqual([]);
  });
});
