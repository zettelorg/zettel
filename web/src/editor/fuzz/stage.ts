import * as Y from "yjs";

import { bodyOf } from "../collab/body";
import { setAttributes } from "../collab/inlinePieces";
import { undoManagerOf } from "./client";
import { LINES } from "./modelPage";
import { closeClients, outline, Pair } from "./pair";
import { SEED_CLIENT } from "./seed";

/** So many sequences share two editors. What is dead on their page slows them down after a while. */
const SHARED = 20;

/** Two people for one sequence after the other, each on a page of its own. */
export class Stage {
  private pair: Pair | null = null;
  private used = 0;

  next(): Pair {
    if (!this.pair || this.used === SHARED || !this.clear(this.pair)) {
      closeClients();
      this.pair = new Pair(LINES);
      this.used = 0;
    }
    this.used += 1;
    return this.pair;
  }

  /**
   * Somebody else puts new lines in the place of all that there is, and nothing can be undone. Returns
   * whether both have a page as at first.
   */
  private clear(pair: Pair): boolean {
    const settle = () => {
      pair.sync();
      for (const { guard } of [pair.a, pair.b]) guard.allStored();
    };
    settle();
    const other = new Y.Doc();
    Y.applyUpdate(other, Y.encodeStateAsUpdate(pair.a.doc));
    // Not before: Yjs would take another one, and the order of what is written at once hangs on it.
    other.clientID = SEED_CLIENT;
    const updates: Uint8Array[] = [];
    other.on("update", (update: Uint8Array) => updates.push(update));
    const body = bodyOf(other);
    // In two steps: the same text in one of them would be a copy of the old one.
    body.delete(0, body.length);
    other.transact(() => {
      const lines = LINES.map(({ id, text }) => {
        const line = new Y.XmlElement("textBlock");
        line.insert(0, [new Y.XmlText(text)]);
        return { line, id: `${id}${this.used}` };
      });
      body.insert(
        0,
        lines.map(({ line }) => line),
      );
      for (const { line, id } of lines) setAttributes(line, { id, indent: 0, kind: "paragraph" });
    });
    other.destroy();
    for (const client of [pair.a, pair.b]) {
      for (const update of updates) client.receive([update]);
      undoManagerOf(client).clear();
    }
    settle();
    const page = LINES.map(({ text }) => text).join(" | ");
    return [pair.a, pair.b].every((client) => outline(client) === page);
  }
}
