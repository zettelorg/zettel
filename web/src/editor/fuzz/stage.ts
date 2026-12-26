import * as Y from "yjs";

import { bodyOf } from "../collab/body";
import { setAttributes } from "../collab/inlinePieces";
import { undoManagerOf } from "./client";
import { closeClients, outline, Pair } from "./pair";
import { block, SEED_CLIENT } from "./seed";

/** Lines that all say something else, and lines of which two say the same. */
const DIFFERENT = ["ab", "cd", "yz"];
const EQUAL = ["ab", "cd", "cd"];

/** What a page with different lines says, with the letters of the equal ones. */
export const asEqual = (page: string): string => page.replaceAll("y", "c").replaceAll("z", "d");

const open = (lines: readonly string[]): Pair =>
  new Pair(lines.map((text, index) => block(`b${index}`, text)));

/** So many sequences share their editors. What is dead on their page slows them down after a while. */
const SHARED = 20;

interface Pairs {
  different: Pair;
  equal: Pair;
}

/** Two people for one sequence after the other, each on a page of its own, and once more with equal lines. */
export class Stage {
  private pairs: Pairs | null = null;
  private used = 0;

  next(): Pairs {
    const isFresh =
      this.pairs !== null &&
      this.used < SHARED &&
      this.clear(this.pairs.different, DIFFERENT) &&
      this.clear(this.pairs.equal, EQUAL);
    if (!this.pairs || !isFresh) {
      closeClients();
      this.pairs = { different: open(DIFFERENT), equal: open(EQUAL) };
      this.used = 0;
    }
    this.used += 1;
    return this.pairs;
  }

  /**
   * Somebody else puts new lines in the place of all that there is, and nothing can be undone. Returns
   * whether both have a page as at first.
   */
  private clear(pair: Pair, texts: readonly string[]): boolean {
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
      const lines = texts.map((text, index) => {
        const line = new Y.XmlElement("textBlock");
        line.insert(0, [new Y.XmlText(text)]);
        return { line, id: `b${index}-${this.used}` };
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
    return [pair.a, pair.b].every((client) => outline(client) === texts.join(" | "));
  }
}
