import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, posix, relative } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

const src = fileURLToPath(new URL("../src", import.meta.url));

/** Every source file below a folder that is no test, by its path from `src`. */
function sources(folder: string): string[] {
  return readdirSync(folder).flatMap((name) => {
    const path = join(folder, name);
    if (statSync(path).isDirectory()) return sources(path);
    return /\.tsx?$/.test(name) && !/\.test\.tsx?$/.test(name) ? [relative(src, path)] : [];
  });
}

const read = (path: string): string => readFileSync(join(src, path), "utf8");

const all = sources(src);

/** The files in which `pattern` is found. */
const naming = (pattern: RegExp, among: string[] = all): string[] =>
  among.filter((path) => pattern.test(read(path))).sort();

/** A name that a file is taken by, as its path from `src` without an ending. A package is its own name. */
function fileOf(name: string, by: string): string {
  const bare = name.replace(/\?.*$/, "").replace(/\.[cm]?[jt]sx?$/, "");
  if (bare.startsWith("@/")) return bare.slice(2);
  return bare.startsWith(".") ? posix.join(posix.dirname(by), bare) : bare;
}

/**
 * The files that a text takes: whatever stands after `from`, after `import` with or without a
 * bracket, and in the address of a worker. In any quotes, with or without the ending of the file,
 * by whichever road to it.
 */
function taken(text: string, by: string): string[] {
  const named = /(?:\bfrom\s*|\bimport\s*\(?\s*|\bnew URL\(\s*)(["'`])([^"'`\n]+)\1/g;
  return [...text.matchAll(named)].map(([, , name = ""]) => fileOf(name, by));
}

/** The files that take this one, or anything of this package. */
const takers = (file: string, among: string[] = all): string[] =>
  among
    .filter((path) =>
      taken(read(path), path).some((name) => name === file || name.startsWith(`${file}/`)),
    )
    .sort();

describe("what a file takes", () => {
  // Every rule below that says who takes a file asks this. A search for `"./answer"` would not see
  // the first of these.
  it("is seen with the ending of the file, in other quotes, by another road, and when it is handed on", () => {
    for (const line of [
      'import { answer } from "./answer.ts";',
      "import { answer } from './answer';",
      'const { answer } = await import("./answer.js");',
      "const { answer } = await import(`./answer`);",
      'import {\n  answer,\n} from "./answer";',
      'import type { Answer } from "./answer";',
      'import "./answer";',
      'export * from "../diagram/answer";',
      'import { answer } from "@/ui/shown/diagram/answer.ts";',
      'new Worker(new URL("./answer.ts", import.meta.url));',
    ]) {
      expect(taken(line, "ui/shown/diagram/other.ts"), line).toEqual(["ui/shown/diagram/answer"]);
    }
    expect(taken('import mermaid from "mermaid";', "ui/any.ts")).toEqual(["mermaid"]);
  });
});

/** What shows a block where both the editor and a reader take it, and the reader's own side. */
const shown = all.filter((path) => /^(ui\/shown|features\/blocks)\//.test(path));

describe("what a diagram is shown as", () => {
  // The picture of a stranger's source is only ever an image. That holds because one function
  // makes its address, and nothing else reads the picture but what copies it for the writer.
  // The gallery has a picture of its own making for the card of a link, which nobody wrote.
  it("is an address that one function makes", () => {
    expect(naming(/data:image\/svg/)).toEqual([
      "gallery/editor-host.ts",
      "ui/shown/diagram/draw.ts",
    ]);
  });

  // `svg` is what a drawing has its picture in. Whoever reads that could make elements of it. The
  // worker takes it from the library and hands it to the page (`protocol.ts` says in what shape),
  // the page makes it inert and an address, and the editor copies it.
  it("is read as its parts by what draws it and by what copies it in the editor, and by nothing else", () => {
    expect(naming(/[.{]\s*svg\b/)).toEqual([
      "editor/ui/shown/mermaid/copy.ts",
      "ui/shown/diagram/answer.ts",
      "ui/shown/diagram/draw.ts",
      "ui/shown/diagram/protocol.ts",
    ]);
  });
});

describe("what draws a diagram", () => {
  // No source of a diagram can keep the page's thread: some keep the library busy for minutes. That
  // holds because the library is in a worker and nowhere else. One file has the library, only the
  // worker's own file takes that one, and one place starts the worker.
  it("has the library in one file, which only the worker takes, and one place starts the worker", () => {
    expect(takers("mermaid")).toEqual(["ui/shown/diagram/answer.ts"]);
    // A test has no workers: its stand-in runs the worker's code in the thread of the test.
    expect(takers("ui/shown/diagram/answer")).toEqual([
      "test/drawer.ts",
      "ui/shown/diagram/worker.ts",
    ]);
    expect(takers("ui/shown/diagram/worker")).toEqual(["ui/shown/diagram/spawn.ts"]);
  });
});

describe("what reads code", () => {
  // Some code keeps a grammar busy for seconds. The editor reads the code of its own page, which a
  // member wrote, in the page's thread. A text that is only read (the page of a public link, an
  // older version) never does: there the grammars are in a worker. So one file has the grammars,
  // and only the editor and the worker's own file take that one.
  it("has the grammars in one file, which only the editor and the worker take, and one place starts the worker", () => {
    expect(takers("lowlight")).toEqual(["ui/shown/code/tokenizer.ts"]);
    expect(takers("highlight.js")).toEqual(["ui/shown/code/tokenizer.ts"]);
    expect(takers("ui/shown/code/tokenizer")).toEqual([
      "editor/ui/code/colours.ts",
      "ui/shown/code/answer.ts",
    ]);
    expect(takers("ui/shown/code/answer")).toEqual([
      "test/code-reader.ts",
      "ui/shown/code/worker.ts",
    ]);
    expect(takers("ui/shown/code/worker")).toEqual(["ui/shown/code/spawn.ts"]);
    // The colours of the pieces come with the rule for what is read, to the editor and to a reader.
    expect(takers("ui/shown/code/tokens.css")).toEqual(["ui/shown/code/read.ts"]);
  });
});

describe("what reads formulas", () => {
  // A formula is a stranger's text as well: it can define words that stand for more words. So the library is in a
  // worker, and what it makes comes to the page as data, through the list of what a formula may be drawn with.
  it("has the library in one file, which only the worker takes, and whose answer goes through the list", () => {
    expect(takers("temml")).toEqual([
      "ui/shown/formula/answer.ts",
      "ui/shown/formula/element.ts",
      "ui/shown/formula/temml.d.ts",
    ]);
    // The page has the stylesheet of it, and no code. The last of the three has only its types.
    expect(read("ui/shown/formula/element.ts")).toMatch(/^import "temml\/dist\/[\w-]+\.css";$/m);
    expect(takers("ui/shown/formula/answer")).toEqual([
      "test/formulas.ts",
      "ui/shown/formula/worker.ts",
    ]);
    expect(takers("ui/shown/formula/worker")).toEqual(["ui/shown/formula/spawn.ts"]);
    expect(takers("ui/shown/formula/allowed")).toEqual(["ui/shown/formula/answer.ts"]);
    expect(naming(/createElementNS\(MATHML/)).toEqual(["ui/shown/formula/element.ts"]);
  });
});

describe("a worker", () => {
  // The search for titles has one of its own. The others do what a stranger's text asks for.
  it("is started in four places", () => {
    expect(naming(/new Worker\(/)).toEqual([
      "lib/title-index/index.ts",
      "ui/shown/code/spawn.ts",
      "ui/shown/diagram/spawn.ts",
      "ui/shown/formula/spawn.ts",
    ]);
  });

  // Nothing that shows a block fetches a file by a name that a text gave it.
  it("or any other file is fetched by a name that is written down", () => {
    expect(naming(/\bimport\(\s*[^"\s]/, shown)).toEqual([]);
    // An address beside the file itself is one of a worker: only what starts one makes such an address.
    expect(naming(/import\.meta/, shown)).toEqual([
      "ui/shown/code/spawn.ts",
      "ui/shown/diagram/spawn.ts",
      "ui/shown/formula/spawn.ts",
    ]);
  });
});

describe("what shows a block that somebody wrote", () => {
  it("never makes an element of this page from a source", () => {
    const makes =
      /innerHTML|outerHTML|insertAdjacentHTML|dangerouslySetInnerHTML|document\.write|srcdoc|createContextualFragment/i;
    expect(naming(makes, shown)).toEqual([]);
  });

  // `inert.ts` reads a picture to take out of it what would lead anywhere. What it reads never
  // becomes a part of a page.
  it("reads a source as a document only to make a picture inert", () => {
    expect(naming(/DOMParser|parseFromString/, shown)).toEqual(["ui/shown/diagram/inert.ts"]);
  });

  // The other frame that the app has is the player of another site, which shows nothing that
  // somebody wrote. One file makes it, for who writes a page and for a visitor.
  it("has one frame, at one address, and one file that makes it", () => {
    const frames = /createElement\("iframe"\)|<iframe/;
    expect(naming(frames)).toEqual(["ui/shown/embed/Player.tsx", "ui/shown/html/frame.ts"]);
    expect(takers("ui/shown/embed/Player")).toEqual([
      "editor/ui/shown/embed/EmbedBlock.tsx",
      "features/blocks/cards.tsx",
    ]);
    expect(naming(/["\x27`]\/sandbox\//)).toEqual(["ui/shown/html/frame.ts"]);
    const frame = read("ui/shown/html/frame.ts");
    expect(/setAttribute\("sandbox", "([^"]*)"\)/.exec(frame)?.[1]).toBe("allow-scripts");
    expect(/\.sandbox\b/.test(frame)).toBe(false);
  });

  // Whatever the reason, one component puts the source in the place of what a block shows.
  it("is made its source in one place", () => {
    expect(naming(/rb-unshown/)).toEqual(["features/blocks/unshown.tsx"]);
  });

  // A reader fetches what shows such a block only for a text that has one. The files that every
  // reader has take nothing of it but types, and ask for one file (`written.tsx`) when a text has
  // code in a language or HTML. That one asks for what draws and frames when a block needs them,
  // and for the worker that reads code.
  it("is not a part of what every reader fetches", () => {
    const later = [
      "features/blocks/written.tsx",
      "features/blocks/coloured.tsx",
      "features/blocks/unshown.tsx",
      "features/blocks/shownParts.ts",
      "features/blocks/framed.tsx",
      "features/blocks/picture.tsx",
      "features/blocks/cards.tsx",
      "features/blocks/players.ts",
      "features/blocks/set-formula.tsx",
    ];
    const blocks = shown.filter((path) => path.startsWith("features/blocks/"));
    const first = blocks.filter((path) => !later.includes(path));
    expect(naming(/^import (?!type )[^;]*from "@\/ui\/shown[^"]*";/m, first)).toEqual([]);
    const takesLater = new RegExp(
      `^import (?!type )[^;]*from "\\./(${later.map((path) => path.replace(/^.*\/|\.tsx?$/g, "")).join("|")})";`,
      "m",
    );
    expect(naming(takesLater, first)).toEqual([]);
    expect(naming(/import\("\.\/written"\)/, blocks)).toEqual(["features/blocks/shown.tsx"]);
    expect(naming(/import\("\.\/shownParts"\)/, blocks)).toEqual(["features/blocks/written.tsx"]);
    expect(naming(/import\("\.\/cards"\)/, blocks)).toEqual(["features/blocks/link-leaves.tsx"]);
    expect(takers("ui/shown/code/colours")).toEqual(["features/blocks/coloured.tsx"]);
  });
});
