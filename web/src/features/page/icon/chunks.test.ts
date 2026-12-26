import { describe, expect, it } from "vitest";

/** Every source file of the page screen that is no test, as text. */
const sources = import.meta.glob<string>(["../**/*.{ts,tsx}", "!../**/*.test.*"], {
  query: "?raw",
  import: "default",
  eager: true,
});

/** The files that name `what` in an import, with the lines that do. */
function importsOf(what: string): Record<string, string[]> {
  const found: Record<string, string[]> = {};
  for (const [file, text] of Object.entries(sources)) {
    const lines = text.split("\n").filter((line) => /\bimport\b/.test(line) && line.includes(what));
    if (lines.length > 0) found[file] = lines.map((line) => line.trim());
  }
  return found;
}

/**
 * The picker and its emoji are 56 kB that most openings of a page never need. One static import
 * anywhere would put them into the chunk of the screen, and no size check would notice: the two
 * together are still under the cap for one chunk.
 */
describe("what is loaded only when an icon is chosen", () => {
  it("the table of emoji: asked for with import(), from the picker alone", () => {
    expect(importsOf("emoji.tsv")).toEqual({
      "./icon-picker.tsx": [
        'const { default: table } = await import("./emoji.tsv?raw");',
        'void import("./emoji.tsv?raw").catch(() => undefined);',
      ],
    });
  });

  it("the picker: asked for with import(), from the button alone", () => {
    expect(importsOf("icon-picker")).toEqual({
      "./page-icon.tsx": ['const picker = () => import("./icon-picker");'],
    });
  });

  it("the library that draws the picker: in the picker, and as a type where its data is read", () => {
    expect(Object.keys(importsOf('"frimousse"')).sort()).toEqual([
      "./emoji-table.ts",
      "./icon-picker.tsx",
    ]);
    expect(importsOf('"frimousse"')["./emoji-table.ts"]).toEqual([
      'import type { EmojiData } from "frimousse";',
    ]);
  });
});
