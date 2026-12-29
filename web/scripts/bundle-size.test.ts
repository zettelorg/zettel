import { describe, expect, it } from "vitest";

import { checkBundle, withSteadyNames } from "./bundle-size.ts";

const kB = (size: number) => Math.round(size * 1000);

/** What is drawn in the place of the app for somebody with a public link. */
const VISITOR = "src/features/visitor/app.tsx";
/** The quick note, a screen of the app that stands without its shell. */
const NOTE = "src/features/capture/index.ts";

/**
 * An entry with one shared chunk and one lazy screen, which imports the shared chunk as well, the
 * pages of a public link, which share a chunk with nobody that loads first, and the quick note,
 * which is one file on top of what loads first.
 */
const manifest = {
  "index.html": {
    file: "assets/index.js",
    name: "index",
    isEntry: true,
    imports: ["_shared.js", "_react.js"],
    dynamicImports: ["src/settings.ts", VISITOR, NOTE],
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
  [VISITOR]: {
    file: "assets/app.js",
    name: "app",
    isDynamicEntry: true,
    imports: ["_shared.js", "index.html", "_blocks.js"],
  },
  [NOTE]: {
    file: "assets/note.js",
    name: "index",
    isDynamicEntry: true,
    imports: ["_shared.js", "index.html"],
  },
  "_blocks.js": {
    file: "assets/blocks.js",
    name: "blocks",
    imports: ["_react.js"],
    css: ["assets/blocks.css"],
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
  "assets/app.js": 4,
  "assets/blocks.js": 5,
  "assets/blocks.css": 1,
  "assets/note.js": 4,
};

function check(changed: Record<string, number> = {}, chunks: unknown = manifest) {
  const all = Object.entries({ ...sizes, ...changed });
  return checkBundle(chunks, new Map(all.map(([file, size]) => [file, kB(size)])));
}

describe("the initial load", () => {
  it("is the entry with its static imports and styles, a shared chunk counted once", () => {
    const { summary, problems } = check();
    expect(problems).toEqual([]);
    expect(summary[0]).toBe("initial: 100.0 kB of 154 kB (4 files)");
  });

  it("does not hold a chunk behind import()", () => {
    expect(check({ "assets/settings.js": 59 }).summary[0]).toContain("initial: 100.0 kB");
  });

  it("passes at its cap and fails one byte above", () => {
    expect(check({ "assets/index.js": 94 }).problems).toEqual([]);
    expect(check({ "assets/index.js": 94.001 }).problems).toEqual([
      "initial: 154.1 kB is over 154 kB (assets/index.js 94.1, assets/react.js 30.0, assets/shared.js 20.0, assets/index.css 10.0)",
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
    expect(summary).toContain("initial: 100.0 kB of 154 kB (4 files)");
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

describe("what is drawn in the place of the app", () => {
  const after = (summary: string[]) => summary.find((line) => line.startsWith(VISITOR));

  it("is measured with all it loads on top of the initial load, and with nothing of that load", () => {
    const { summary, problems } = check();
    expect(problems).toEqual([]);
    expect(after(summary)).toBe(`${VISITOR} after the initial load: 10.0 kB of 15 kB`);
    // A larger first load is not counted a second time.
    expect(after(check({ "assets/shared.js": 60 }).summary)).toContain("10.0 kB");
  });

  it("passes at its cap and fails one byte above, though no file of it is over its own", () => {
    expect(check({ "assets/blocks.js": 10 }).problems).toEqual([]);
    expect(check({ "assets/blocks.js": 10.001 }).problems).toEqual([
      `${VISITOR} loads 15.1 kB after the initial load, over 15 kB (assets/app.js, assets/blocks.js, assets/blocks.css)`,
    ]);
  });

  it("fails when it comes to load a chunk of the app, such as the editor", () => {
    const chunks = {
      ...manifest,
      [VISITOR]: { ...manifest[VISITOR], imports: [...manifest[VISITOR].imports, "src/editor.ts"] },
      "src/editor.ts": { file: "assets/editor.js", name: "editor" },
    };
    expect(check({ "assets/editor.js": 200 }, chunks).problems).toEqual([
      `${VISITOR} loads 210.0 kB after the initial load, over 15 kB (assets/app.js, assets/blocks.js, assets/blocks.css, assets/editor.js)`,
    ]);
  });
});

describe("the quick note", () => {
  const after = (summary: string[]) => summary.find((line) => line.startsWith(NOTE));

  it("is measured with all it loads on top of the initial load", () => {
    const { summary, problems } = check();
    expect(problems).toEqual([]);
    expect(after(summary)).toBe(`${NOTE} after the initial load: 4.0 kB of 16 kB`);
  });

  it("fails when it comes to load the editor, or the code of another screen", () => {
    const chunks = {
      ...manifest,
      [NOTE]: { ...manifest[NOTE], imports: [...manifest[NOTE].imports, "src/editor.ts"] },
      "src/editor.ts": { file: "assets/editor.js", name: "editor" },
    };
    expect(check({ "assets/editor.js": 200 }, chunks).problems).toEqual([
      `${NOTE} loads 204.0 kB after the initial load, over 16 kB (assets/note.js, assets/editor.js)`,
    ]);
    const withScreen = {
      ...manifest,
      [NOTE]: { ...manifest[NOTE], imports: [...manifest[NOTE].imports, "src/settings.ts"] },
    };
    expect(check({}, withScreen).problems).toEqual([]);
    expect(check({ "assets/settings.js": 12 }, withScreen).problems).toEqual([
      `${NOTE} loads 17.0 kB after the initial load, over 16 kB (assets/note.js, assets/settings.js, assets/settings.css)`,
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
    [
      "no pages of a public link, as after their module got another name",
      {
        "index.html": manifest["index.html"],
        "_shared.js": manifest["_shared.js"],
        "_react.js": manifest["_react.js"],
      },
      `${VISITOR} is not in the manifest`,
    ],
    [
      "no quick note, as after its module got another name",
      Object.fromEntries(Object.entries(manifest).filter(([key]) => key !== NOTE)),
      `${NOTE} is not in the manifest`,
    ],
  ])("throws for %s", (_what, chunks, message) => {
    expect(() => check({}, chunks)).toThrow(message);
  });
});

describe("the names of other files in a file that is weighed", () => {
  const built = new Set(["shell-AAAAAAAA.js", "dist-BBBBBBBB.js", "dist-CCCCCCCC.js", "a.css"]);
  const naming = (shell: string, one: string, other: string, build = "0123456789abcdef") =>
    `import"./dist-${one}.js";f(["assets/shell-${shell}.js","assets/dist-${other}.js","assets/dist-${one}.js"]);const b=\`${build}\``;
  const steady = (text: string, build = "0123456789abcdef") => withSteadyNames(text, built, build);

  it("are the same whatever the content of those files made of them", () => {
    const before = steady(naming("AAAAAAAA", "BBBBBBBB", "CCCCCCCC"));
    const others = new Set(["shell-_x-9Zq0L.js", "dist-Qw3-r_TY.js", "dist-00000000.js"]);
    const after = withSteadyNames(
      naming("_x-9Zq0L", "Qw3-r_TY", "00000000"),
      others,
      "0123456789abcdef",
    );
    expect(after).toBe(before);
    expect(before).not.toContain("AAAAAAAA");
  });

  it("stay as long as they were, and two files stay two", () => {
    const text = naming("AAAAAAAA", "BBBBBBBB", "CCCCCCCC");
    const names = steady(text).match(/dist-[\w-]{8}\.js/g);
    expect(steady(text)).toHaveLength(text.length);
    expect(new Set(names).size).toBe(2);
    // The same file has the same name wherever the text names it.
    expect(names?.[0]).toBe(names?.[2]);
  });

  it("leave alone what only looks like the name of a file", () => {
    const text = 'const key="some-property.js";import"./gone-DDDDDDDD.js";';
    expect(steady(text)).toBe(text);
  });

  it("do not tell one build from the next by its id", () => {
    const one = steady(
      naming("AAAAAAAA", "BBBBBBBB", "CCCCCCCC", "aaaaaaaaaaaaaaaa"),
      "aaaaaaaaaaaaaaaa",
    );
    const next = steady(
      naming("AAAAAAAA", "BBBBBBBB", "CCCCCCCC", "bbbbbbbbbbbbbbbb"),
      "bbbbbbbbbbbbbbbb",
    );
    expect(next).toBe(one);
    expect(one).not.toContain("aaaaaaaaaaaaaaaa");
  });
});
