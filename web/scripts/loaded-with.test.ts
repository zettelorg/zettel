import { describe, expect, it } from "vitest";

import { type BuiltFile, loadedWith } from "./loaded-with.ts";

const file = (
  modules: readonly string[],
  imports: readonly string[] = [],
  starts: string | null = null,
): BuiltFile => ({ modules, imports, starts });

/**
 * A first file, a page for visitors that reads blocks, and a panel that is fetched when somebody
 * opens it. The page and the panel import the first file back, as built files do.
 */
const build = new Map([
  ["first.js", file(["/web/src/main.tsx", "/web/src/ui/Button.tsx"], [], "/web/index.html")],
  [
    "app.js",
    file(
      ["/web/src/features/visitor/app.tsx"],
      ["first.js", "blocks.js"],
      "/web/src/features/visitor/app.tsx",
    ),
  ],
  ["blocks.js", file(["/web/src/features/blocks/inline.tsx"], ["first.js", "icons.js"])],
  ["icons.js", file(["/web/node_modules/icons/left.mjs"])],
  [
    "root.js",
    file(
      ["/web/src/features/comments/root.tsx"],
      ["first.js", "blocks.js"],
      "/web/src/features/comments/root.tsx",
    ),
  ],
]);

describe("loadedWith", () => {
  it("has the modules of the file that starts the entry and of all that it imports, however far", () => {
    expect(loadedWith(build, "/src/features/visitor/app.tsx")).toEqual([
      "/web/src/features/visitor/app.tsx",
      "/web/src/main.tsx",
      "/web/src/ui/Button.tsx",
      "/web/src/features/blocks/inline.tsx",
      "/web/node_modules/icons/left.mjs",
    ]);
  });

  it("has nothing of a file that only fetches what the entry also loads", () => {
    const loaded = loadedWith(build, "/src/features/visitor/app.tsx");
    expect(loaded.filter((id) => id.includes("/src/features/comments/"))).toEqual([]);
    expect(loadedWith(build, "/index.html")).toEqual([
      "/web/src/main.tsx",
      "/web/src/ui/Button.tsx",
    ]);
  });

  it("has what a file that the entry imports brings with it", () => {
    const shared = new Map(build).set(
      "blocks.js",
      file(["/web/src/features/blocks/inline.tsx"], ["first.js", "root.js"]),
    );
    expect(loadedWith(shared, "/src/features/visitor/app.tsx")).toContain(
      "/web/src/features/comments/root.tsx",
    );
  });

  it("ends when two files import each other", () => {
    const round = new Map([
      ["a.js", file(["/a.ts"], ["b.js"], "/a.ts")],
      ["b.js", file(["/b.ts"], ["a.js"])],
    ]);
    expect(loadedWith(round, "/a.ts")).toEqual(["/a.ts", "/b.ts"]);
  });

  it("passes over an import that is no file of the build", () => {
    const outside = new Map([["a.js", file(["/a.ts"], ["https://example.org/x.js"], "/a.ts")]]);
    expect(loadedWith(outside, "/a.ts")).toEqual(["/a.ts"]);
  });

  it("refuses an entry that no file starts", () => {
    expect(() => loadedWith(build, "/src/features/visitor/gone.tsx")).toThrow(
      "no file of the build starts /src/features/visitor/gone.tsx",
    );
  });
});
