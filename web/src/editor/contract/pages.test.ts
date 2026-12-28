import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { moveUp } from "../flat/moving";
import { indent } from "../flat/nesting";
import { turnInto } from "../flat/turnInto";
import { select, type } from "../fuzz/client";
import { closeClientsAfterEach, openClient, Pair, runAt } from "../fuzz/pair";
import { block, storedPage } from "../fuzz/seed";
import { fromBase64, toBase64 } from "./base64";
import { editedBlocks, pageCases, threads } from "./pages";

closeClientsAfterEach();

/** A page that two people edited, with everything a history leaves in the stored form. */
function editedPage(): Uint8Array {
  const pair = new Pair([block("x", "Pln"), block("y", "two"), block("z", "three")]);
  runAt(pair.a, 0, 0, turnInto({ kind: "heading", level: 2 }));
  type(pair.b, 0, 2, "a");
  runAt(pair.a, 2, 0, moveUp);
  type(pair.b, 2, 5, "!");
  pair.sync();
  runAt(pair.b, 2, 0, indent);
  runAt(pair.a, 1, 0, turnInto({ kind: "todo" }));
  select(pair.a, 2, 0, 2);
  pair.a.editor.commands.setMark("comment", { threadId: threads.first });
  select(pair.b, 2, 1, 3);
  pair.b.editor.commands.setMark("comment", { threadId: threads.second });
  expect(pair.merged()).toBe("heading:Plan | todo:three! | >two");
  return Y.encodeStateAsUpdate(pair.a.doc);
}

/** Read by the server's tests, which have to find these blocks in the update. */
describe("what the editor writes", () => {
  const written = [
    ...pageCases.map(({ name, content, blocks }) => ({
      name,
      blocks,
      update: () => storedPage(content),
    })),
    { name: "edited", blocks: editedBlocks, update: editedPage },
  ];

  it.each(written)("$name", async ({ name, blocks, update }) => {
    const bytes = update();
    const fixture = `${JSON.stringify({ blocks, update: toBase64(bytes) }, null, 2)}\n`;
    await expect(fixture).toMatchFileSnapshot(`./editor-${name}.json`);
    expect(opened(bytes)).toEqual({ writes: 0, errors: [] });
  });
});

/** What opening a stored page does to it, which has to be nothing. */
function opened(update: Uint8Array) {
  const client = openClient(update);
  let writes = 0;
  client.doc.on("update", () => writes++);
  client.editor.view.dispatch(client.editor.state.tr.setMeta("addToHistory", false));
  const stored = Y.encodeStateVector(client.doc);
  const received = new Y.Doc();
  Y.applyUpdate(received, update);
  expect(stored).toEqual(Y.encodeStateVector(received));
  return { writes, errors: client.contentErrors };
}

/** Every text in the blocks of a fixture, in order. A mark has a `text` as well: its colour. */
function textsIn(value: unknown): string[] {
  if (typeof value !== "object" || value === null) return [];
  if (Array.isArray(value)) return value.flatMap((entry: unknown) => textsIn(entry));
  return Object.entries(value).flatMap(([name, entry]: [string, unknown]) => {
    if (name === "marks") return [];
    return name === "text" && typeof entry === "string" ? [entry] : textsIn(entry);
  });
}

describe("what the server writes opens without a change", () => {
  const generated = import.meta.glob<unknown>("./generated/rust-*.json", {
    eager: true,
    import: "default",
  });

  it.each(Object.entries(generated))("%s", (_name, fixture) => {
    const fields = new Map<string, unknown>(Object.entries(fixture ?? {}));
    const update = fields.get("update");
    if (typeof update !== "string") throw new Error("The fixture has no update");
    const bytes = fromBase64(update);
    expect(opened(bytes)).toEqual({ writes: 0, errors: [] });
    const { textContent } = openClient(bytes).editor.state.doc;
    for (const text of textsIn(fields.get("blocks"))) expect(textContent).toContain(text);
  });
});
