/** Caps in bytes, compressed as `check-bundle.ts` says, a kB being 1000. They only go down. */
const INITIAL_CAP = 166_000;
const CHUNK_CAP = 60_000;
/** By the name of the chunk in the manifest. Only a chunk that no first page needs belongs here. */
const LARGER_CHUNKS = new Map([["editor", 215_000]]);
/** The title search. It is loaded after the first paint. */
const WASM_CAP = 150_000;
/**
 * What is shown without the shell of the app, by the module that starts it in the manifest: all
 * that it loads on top of the first load has a cap of its own.
 *
 * - Somebody who opens a public link has no account, and gets neither the shell of the app nor the
 *   editor: either would be over this cap.
 * - The quick note is there at once, in a small window of its own: it loads nothing of the editor,
 *   of the tree of pages or of another screen, and none of the lists that open above a page
 *   (`Select`, `Menu`), which weigh more than twice all of it.
 */
const WITHOUT_THE_SHELL = new Map([
  ["src/features/visitor/app.tsx", 15_000],
  ["src/features/capture/index.ts", 16_000],
]);

export interface Verdict {
  /** What was measured: the first load, then every other file, the largest first. */
  summary: string[];
  /** What is over its cap. Empty when the bundle passes. */
  problems: string[];
}

interface Chunk {
  key: string;
  file: string;
  name: string;
  isEntry: boolean;
  /** The chunks and the stylesheets that load with it. */
  imports: string[];
  css: string[];
}

const entriesOf = (value: unknown): [string, unknown][] =>
  typeof value === "object" && value !== null ? Object.entries(value) : [];

function strings(value: unknown): string[] {
  const items: unknown[] = Array.isArray(value) ? value : [];
  return items.filter((item) => typeof item === "string");
}

function readChunk(key: string, value: unknown): Chunk {
  const fields = new Map(entriesOf(value));
  const file = fields.get("file");
  if (typeof file !== "string") throw new Error(`${key} names no file in the manifest`);
  const name = fields.get("name");
  return {
    key,
    file,
    name: typeof name === "string" ? name : "",
    isEntry: fields.get("isEntry") === true,
    imports: strings(fields.get("imports")),
    css: strings(fields.get("css")),
  };
}

/** The files that load with the chunks `from`: theirs, and those of all they import statically. */
function filesWith(chunks: ReadonlyMap<string, Chunk>, from: readonly string[]): Set<string> {
  const seen = new Set(from);
  const files = new Set<string>();
  // A `Set` also visits what is added while it is walked.
  for (const key of seen) {
    const chunk = chunks.get(key) ?? readChunk(key, undefined);
    for (const file of [chunk.file, ...chunk.css]) files.add(file);
    for (const imported of chunk.imports) seen.add(imported);
  }
  return files;
}

/** The files a browser needs before it can show anything: the entry, and all it imports statically. */
function initialFiles(chunks: ReadonlyMap<string, Chunk>): Set<string> {
  const entries = [...chunks.values()].filter((chunk) => chunk.isEntry).map((chunk) => chunk.key);
  if (entries.length === 0) throw new Error("no entry in the manifest");
  return filesWith(chunks, entries);
}

/** What a file may weigh that is not part of the first load. `name` is that of its chunk. */
const capOf = (file: string, name: string) =>
  file.endsWith(".wasm") ? WASM_CAP : (LARGER_CHUNKS.get(name) ?? CHUNK_CAP);

/** In kB, rounded up, so that nothing over a cap prints as the cap. */
const shown = (bytes: number) => (Math.ceil(bytes / 100) / 10).toFixed(1);

/**
 * Compares a build with the caps. `manifest` is Vite's `manifest.json`; `sizes` has the compressed
 * size of every script, stylesheet and WebAssembly file in the build. The manifest decides only what loads first, so a file
 * it does not name (a worker) is measured too. Throws when there is no build to measure.
 */
export function checkBundle(manifest: unknown, sizes: ReadonlyMap<string, number>): Verdict {
  const chunks = new Map(entriesOf(manifest).map(([key, value]) => [key, readChunk(key, value)]));
  const initial = [...initialFiles(chunks)].map((file) => {
    const size = sizes.get(file);
    if (size === undefined) throw new Error(`${file} is not in the build`);
    return { file, size };
  });
  initial.sort((a, b) => b.size - a.size);
  const total = initial.reduce((sum, { size }) => sum + size, 0);

  const summary = [
    `initial: ${shown(total)} kB of ${shownCap(INITIAL_CAP)} (${initial.length} files)`,
  ];
  const problems: string[] = [];
  if (total > INITIAL_CAP) {
    const parts = initial.map(({ file, size }) => `${file} ${shown(size)}`).join(", ");
    problems.push(`initial: ${shown(total)} kB is over ${shownCap(INITIAL_CAP)} (${parts})`);
  }

  const first = new Set(initial.map(({ file }) => file));
  const names = new Map([...chunks.values()].map(({ file, name }) => [file, name]));
  const others = [...sizes].filter(([file]) => !first.has(file)).sort(([, a], [, b]) => b - a);
  for (const [file, size] of others) {
    const cap = capOf(file, names.get(file) ?? "");
    summary.push(`${file}: ${shown(size)} kB of ${shownCap(cap)}`);
    if (size > cap) problems.push(`${file}: ${shown(size)} kB is over ${shownCap(cap)}`);
  }
  for (const [key, cap] of WITHOUT_THE_SHELL) {
    // A module that was renamed would otherwise pass by measuring nothing.
    if (!chunks.has(key)) throw new Error(`${key} is not in the manifest`);
    const more = [...filesWith(chunks, [key])].filter((file) => !first.has(file));
    const size = more.reduce((sum, file) => sum + (sizes.get(file) ?? 0), 0);
    summary.push(`${key} after the initial load: ${shown(size)} kB of ${shownCap(cap)}`);
    if (size > cap) {
      problems.push(
        `${key} loads ${shown(size)} kB after the initial load, over ${shownCap(cap)} (${more.join(", ")})`,
      );
    }
  }
  return { summary, problems };
}

function shownCap(bytes: number): string {
  return `${bytes / 1000} kB`;
}
