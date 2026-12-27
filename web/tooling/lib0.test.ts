import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { expect, it } from "vitest";

/**
 * The build puts `src/editor/plainLib0.ts` in the place of `lib0/logging` and `lib0/dom`
 * (`vite.config.ts`). That is right only while nothing asks the two for more than the stub gives.
 */

const web = join(import.meta.dirname, "..");
const store = join(web, "node_modules/.pnpm");

/** What the stub gives. It is read and not loaded: it is written for a browser. */
const given = [
  ...readFileSync(join(web, "src/editor/plainLib0.ts"), "utf8").matchAll(/^export const (\w+)/gm),
].map(([, name = ""]) => name);

/** The packages that build on `lib0`. */
const CAN_USE_IT = /^(?:@tiptap\+|y-|yjs@)/;
/**
 * What lies beside them and is not what a browser gets: their sources, their tests, and `lib0`
 * itself, whose modules import each other by path, and only its tools by this name.
 */
const NOT_BUILT = /^lib0\/|(?:^|\/)(?:src|tests?|testHelper)(?:\/|\.m?js$)/;

const files = readdirSync(store)
  .filter((name) => CAN_USE_IT.test(name))
  .flatMap((name) => {
    const folder = join(store, name, "node_modules");
    return readdirSync(folder, { recursive: true, encoding: "utf8" })
      .filter((file) => /\.m?js$/.test(file) && !NOT_BUILT.test(file))
      .map((file) => join(folder, file));
  });

/** What a file uses of a module of `lib0`, by name. An import of another form is named as it is. */
function used(file: string, module: "dom" | "logging"): string[] {
  const text = readFileSync(file, "utf8");
  const imports = text.matchAll(
    new RegExp(`import\\s*([^;"']*?)\\s*from\\s*["']lib0/${module}(?:\\.js)?["']`, "g"),
  );
  return [...imports].flatMap(([, what = ""]) => {
    const name = /^\*\s+as\s+(\w+)$/.exec(what)?.[1];
    if (name === undefined) return [what];
    const members = text.matchAll(new RegExp(`(?<![.\\w])${name}\\.(\\w+)`, "g"));
    return [...members].map(([, member = ""]) => member);
  });
}

const askedOf = (module: "dom" | "logging"): string[] => [
  ...new Set(files.flatMap((file) => used(file, module))),
];

it("stands in for modules that nothing asks for more than this", () => {
  // The package is there: a store that is laid out another way would let anything pass.
  expect(files.some((file) => file.endsWith("/yjs/dist/yjs.mjs"))).toBe(true);
  expect(askedOf("dom")).toEqual(["doc"]);
  expect(["doc", ...askedOf("logging")].sort()).toEqual(given.sort());
});
