import { describe, expect, it } from "vitest";

import barrel from "./types.ts?raw";

// Only the keys are used; nothing is imported at runtime.
const generated = Object.keys(import.meta.glob("./generated/*.ts")).map((path) =>
  path.replace(/^\.\/generated\//, "").replace(/\.ts$/, ""),
);

/** The parts of the barrel, each as its text. */
const parts = import.meta.glob<string>("./types-*.ts", {
  query: "?raw",
  import: "default",
  eager: true,
});

const lines = (code: string) =>
  code
    .replace(/\/\*[^]*?\*\//g, "")
    .trim()
    .split("\n");

describe("api/types barrel", () => {
  it("re-exports every generated type and declares nothing of its own", () => {
    expect(generated.length).toBeGreaterThan(0);
    const whole = Object.keys(parts).map((path) => `export * from "${path.replace(/\.ts$/, "")}";`);
    expect(whole.length).toBeGreaterThan(0);
    const own = lines(barrel);
    // Each part is there as a whole, once.
    expect(own.filter((line) => line.startsWith("export *")).sort()).toEqual(whole.sort());
    const types = [
      ...own.filter((line) => !whole.includes(line)),
      ...Object.values(parts).flatMap(lines),
    ];
    const expected = generated.map((name) => `export type { ${name} } from "./generated/${name}";`);
    expect(types.sort()).toEqual(expected.sort());
  });
});
