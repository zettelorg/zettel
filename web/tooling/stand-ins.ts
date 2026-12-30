import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

/**
 * Finds out what is asked of a library in whose place the build puts a module of ours (`vite.config.ts`): that is
 * right only while nothing asks for more than the module gives.
 */

const web = join(import.meta.dirname, "..");
const store = join(web, "node_modules/.pnpm");

/** The packages that can build on a part of the editor: ProseMirror, Tiptap, and what binds Yjs. */
const CAN_USE_IT = /^(?:@tiptap\+|prosemirror-|y-|yjs@)/;

function scripts(folder: string): string[] {
  return readdirSync(folder, { recursive: true, encoding: "utf8" })
    .filter((file) => /\.(?:m?js|ts|tsx)$/.test(file) && !file.endsWith(".d.ts"))
    .map((file) => join(folder, file));
}

/** What a file imports from a library, by name. `*` for all of it. */
function taken(file: string, library: string): string[] {
  // What is imported has no quote in it, so an import before it is not taken along.
  const from = `from\\s*["'](?:@tiptap/pm/${library}|prosemirror-${library})["']`;
  const names: string[] = [];
  for (const [, what = ""] of readFileSync(file, "utf8").matchAll(
    new RegExp(`import\\s*([^;"']*?)\\s*${from}`, "g"),
  )) {
    if (!what.includes("{")) names.push("*");
    for (const name of what.replace(/^[^{]*\{|\}.*$/gs, "").split(",")) {
      const [original = ""] = name.trim().split(/\s+as\s+/);
      if (original !== "") names.push(original);
    }
  }
  return names;
}

/**
 * The names that anything imports from this part of ProseMirror, but for the packages that it is made of itself, and
 * the one that only hands it on under another name.
 */
export function askedOf(library: string, own: readonly string[]): string[] {
  const isIt = (name: string) =>
    name.startsWith("@tiptap+pm@") || own.some((one) => name.startsWith(`${one}@`));
  const packages = readdirSync(store).filter((name) => CAN_USE_IT.test(name) && !isIt(name));
  // The packages are there: a store that is laid out another way would let anything pass.
  if (!packages.some((name) => name.startsWith("@tiptap+core@"))) throw new Error("No packages");
  const files = [
    ...packages.flatMap((name) => scripts(join(store, name, "node_modules"))),
    // A module that stands in for one names it for its types.
    ...scripts(join(web, "src")).filter((file) => !/\/editor\/no[A-Z]\w+\.ts$/.test(file)),
  ];
  return [...new Set(files.flatMap((file) => taken(file, library)))].toSorted();
}
