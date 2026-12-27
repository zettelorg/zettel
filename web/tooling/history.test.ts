import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { Schema } from "@tiptap/pm/model";
import { EditorState } from "@tiptap/pm/state";
import { expect, it } from "vitest";

import * as stub from "../src/editor/noHistory.ts";

/**
 * The build puts `src/editor/noHistory.ts` in the place of ProseMirror's history (`vite.config.ts`).
 * That is right only while nothing asks that history for more than the stub gives.
 */

const web = join(import.meta.dirname, "..");
const store = join(web, "node_modules/.pnpm");

/** The two names the history can be imported by. */
const HISTORY = /from\s*["'](?:@tiptap\/pm\/history|prosemirror-history)["']/;
/** One import of it. What is imported has no quote in it, so an import before it is not taken along. */
const IMPORT = new RegExp(`import\\s*([^;"']*?)\\s*${HISTORY.source}`, "g");

/** The packages that can build on an editor's history: ProseMirror, Tiptap, and what binds Yjs. */
const CAN_USE_IT = /^(?:@tiptap\+|prosemirror-|y-|yjs@)/;
/** The history itself, and the package that only hands it on under another name. */
const IS_IT = /^(?:prosemirror-history@|rope-sequence@|@tiptap\+pm@)/;

function scripts(folder: string): string[] {
  return readdirSync(folder, { recursive: true, encoding: "utf8" })
    .filter((file) => /\.(?:m?js|ts|tsx)$/.test(file) && !file.endsWith(".d.ts"))
    .map((file) => join(folder, file));
}

/** What a file imports from the history, by name. `*` for all of it. */
function taken(file: string): string[] {
  const names: string[] = [];
  for (const [, what = ""] of readFileSync(file, "utf8").matchAll(IMPORT)) {
    if (!what.includes("{")) names.push("*");
    for (const name of what.replace(/^[^{]*\{|\}.*$/gs, "").split(",")) {
      const [original = ""] = name.trim().split(/\s+as\s+/);
      if (original !== "") names.push(original);
    }
  }
  return names;
}

it("stands in for a history that nothing asks for more than this", () => {
  const packages = readdirSync(store).filter((name) => CAN_USE_IT.test(name) && !IS_IT.test(name));
  // The packages are there: a store that is laid out another way would let anything pass.
  expect(packages.some((name) => name.startsWith("@tiptap+core@"))).toBe(true);
  const files = [
    ...packages.flatMap((name) => scripts(join(store, name, "node_modules"))),
    ...scripts(join(web, "src")),
  ];
  const asked = new Set(files.flatMap(taken));
  expect([...asked]).toEqual(["closeHistory"]);
  expect(Object.keys(stub)).toEqual(["closeHistory"]);
});

it("leaves a transaction as it is", () => {
  const schema = new Schema({ nodes: { doc: { content: "text*" }, text: {} } });
  const { tr } = EditorState.create({ schema });
  const before = JSON.stringify(tr);
  expect(stub.closeHistory(tr)).toBe(tr);
  expect(JSON.stringify(tr)).toBe(before);
});
