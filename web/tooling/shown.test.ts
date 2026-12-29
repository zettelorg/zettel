import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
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
    expect(naming(/from "mermaid"|import\("mermaid"\)/)).toEqual(["ui/shown/diagram/answer.ts"]);
    const diagram = all.filter((path) => path.startsWith("ui/shown/diagram/"));
    const elsewhere = all.filter((path) => !path.startsWith("ui/shown/diagram/"));
    expect(naming(/["(]\.\/answer"/, diagram)).toEqual(["ui/shown/diagram/worker.ts"]);
    // A test has no workers: its stand-in runs the worker's code in the thread of the test.
    expect(naming(/diagram\/answer"/, elsewhere)).toEqual(["test/drawer.ts"]);
    expect(naming(/\.\/worker(\.ts)?"/, diagram)).toEqual(["ui/shown/diagram/spawn.ts"]);
    expect(naming(/diagram\/worker/, elsewhere)).toEqual([]);
    expect(naming(/new Worker\(/)).toEqual([
      "lib/title-index/index.ts",
      "ui/shown/diagram/spawn.ts",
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
  // somebody wrote and is the editor's alone: where a text is only read, there is none.
  it("has one frame, at one address, and one file that makes it", () => {
    const frames = /createElement\("iframe"\)|<iframe/;
    expect(naming(frames)).toEqual([
      "editor/ui/shown/embed/EmbedBlock.tsx",
      "ui/shown/html/frame.ts",
    ]);
    expect(naming(frames, shown)).toEqual(["ui/shown/html/frame.ts"]);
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
  // code in a language or HTML. That one asks for what draws and frames, and for what reads code,
  // when a block needs them.
  it("is not a part of what every reader fetches", () => {
    const later = [
      "features/blocks/written.tsx",
      "features/blocks/coloured.tsx",
      "features/blocks/unshown.tsx",
      "features/blocks/shownParts.ts",
      "features/blocks/framed.tsx",
      "features/blocks/picture.tsx",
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
    expect(naming(/import\("[^"]*tokenizer"\)/)).toEqual([
      "editor/ui/code/highlight.ts",
      "features/blocks/coloured.tsx",
    ]);
    expect(naming(/^import [^;]*tokenizer";/m)).toEqual([]);
    // Nothing but what reads code takes the grammars, or the colours of its pieces.
    expect(naming(/from "highlight\.js|from "lowlight"|tokens\.css"/)).toEqual([
      "ui/shown/code/tokenizer.ts",
    ]);
  });
});
