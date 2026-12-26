import { describe, expect, it } from "vitest";

import { checkBundle } from "./bundle-size.ts";

const kB = (size: number) => Math.round(size * 1000);

/** An entry with one shared chunk and one lazy screen, which imports the shared chunk as well. */
const manifest = {
  "index.html": {
    file: "assets/index.js",
    name: "index",
    isEntry: true,
    imports: ["_shared.js", "_react.js"],
    dynamicImports: ["src/settings.ts"],
    css: ["assets/index.css"],
    assets: ["assets/font.woff2"],
  },
  "_shared.js": { file: "assets/shared.js", name: "shared", imports: ["_react.js"] },
  "_react.js": { file: "assets/react.js", name: "react" },
  "src/settings.ts": {
    file: "assets/settings.js",
    name: "settings",
    isDynamicEntry: true,
    imports: ["_shared.js", "index.html"],
    css: ["assets/settings.css"],
  },
  "font.woff2": { file: "assets/font.woff2" },
};

/** Gzipped sizes in kB: 100 for what the page loads first. */
const sizes = {
  "assets/index.js": 40,
  "assets/index.css": 10,
  "assets/shared.js": 20,
  "assets/react.js": 30,
  "assets/settings.js": 5,
  "assets/settings.css": 1,
};

function check(changed: Record<string, number> = {}, chunks: unknown = manifest) {
  const all = Object.entries({ ...sizes, ...changed });
  return checkBundle(chunks, new Map(all.map(([file, size]) => [file, kB(size)])));
}

describe("the initial load", () => {
  it("is the entry with its static imports and styles, a shared chunk counted once", () => {
    const { summary, problems } = check();
    expect(problems).toEqual([]);
    expect(summary[0]).toBe("initial: 100.0 kB of 170 kB (4 files)");
  });

  it("does not hold a chunk behind import()", () => {
    expect(check({ "assets/settings.js": 59 }).summary[0]).toContain("initial: 100.0 kB");
  });

  it("passes at its cap and fails one byte above", () => {
    expect(check({ "assets/index.js": 110 }).problems).toEqual([]);
    expect(check({ "assets/index.js": 110.001 }).problems).toEqual([
      "initial: 170.1 kB is over 170 kB (assets/index.js 110.1, assets/react.js 30.0, assets/shared.js 20.0, assets/index.css 10.0)",
    ]);
  });
});

describe("every other file", () => {
  it("has a cap of its own", () => {
    expect(check({ "assets/settings.js": 60, "assets/settings.css": 60 }).problems).toEqual([]);
    expect(check({ "assets/settings.js": 60.001 }).problems).toEqual([
      "assets/settings.js: 60.1 kB is over 60 kB",
    ]);
    expect(check({ "assets/settings.css": 61 }).problems).toEqual([
      "assets/settings.css: 61.0 kB is over 60 kB",
    ]);
  });

  it("counts when the manifest does not name it, as with a worker", () => {
    expect(check({ "assets/worker.js": 61 }).problems).toEqual([
      "assets/worker.js: 61.0 kB is over 60 kB",
    ]);
  });

  it("may be larger when it is WebAssembly, which is no part of the initial load", () => {
    const { summary, problems } = check({ "assets/find.wasm": 150 });
    expect(problems).toEqual([]);
    expect(summary).toContain("initial: 100.0 kB of 170 kB (4 files)");
    expect(summary).toContain("assets/find.wasm: 150.0 kB of 150 kB");
    expect(check({ "assets/find.wasm": 150.001 }).problems).toEqual([
      "assets/find.wasm: 150.1 kB is over 150 kB",
    ]);
  });

  it("may be larger when it is the editor", () => {
    const chunks = { ...manifest, "src/editor.ts": { file: "assets/editor.js", name: "editor" } };
    expect(check({ "assets/editor.js": 215 }, chunks).problems).toEqual([]);
    expect(check({ "assets/editor.js": 216 }, chunks).problems).toEqual([
      "assets/editor.js: 216.0 kB is over 215 kB",
    ]);
  });
});

// Each would otherwise pass by measuring nothing, or less than there is.
describe("a build it cannot measure", () => {
  it.each([
    ["an empty manifest", {}, "no entry"],
    ["no manifest", null, "no entry"],
    ["no entry", { "a.js": { file: "assets/index.js" } }, "no entry"],
    ["an entry without a file", { "index.html": { isEntry: true } }, "index.html names no file"],
    [
      "an import that is missing",
      { "index.html": { file: "assets/index.js", isEntry: true, imports: ["_gone.js"] } },
      "_gone.js names no file",
    ],
    [
      "a file that was not built",
      { "index.html": { file: "assets/gone.js", isEntry: true } },
      "assets/gone.js is not in the build",
    ],
  ])("throws for %s", (_what, chunks, message) => {
    expect(() => check({}, chunks)).toThrow(message);
  });
});
