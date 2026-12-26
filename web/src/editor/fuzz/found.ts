import { blocksOf } from "../collab/blocks";
import { bodyOf } from "../collab/body";
import { isAlive, spansIn } from "../collab/changes";
import { Lineage } from "../collab/lineage";
import { type Heard, readHeard, Received } from "../collab/received";
import { type Span, spansOf } from "../collab/spans";
import type { Client } from "./client";
import type { Pair } from "./pair";

/** The text of a block. */
export function textOf(pair: Pair, index = 0): Span[] {
  const line = blocksOf(bodyOf(pair.a.doc))[index];
  return line ? spansIn(line, isAlive) : [];
}

/** What of the text that was in the first block Ana finds in Bob's copy of it, by its length. */
export function found(pair: Pair, change: (bob: Client) => void, text = textOf(pair)): number[] {
  const body = bodyOf(pair.a.doc);
  const lineage = new Lineage(body);
  const received = new Received(body, lineage);
  let heard: Heard[] = [];
  const receive = pair.a.receive.bind(pair.a);
  pair.a.receive = (updates) => {
    heard = updates.map(readHeard);
    receive(updates);
  };
  pair.a.doc.on("afterTransaction", (transaction) => received.observe(transaction, heard));
  change(pair.b);
  pair.sync({ asOne: true });
  return text.map((span) =>
    spansOf(lineage.aliveOf(span).toDeleteSet()).reduce((sum, { len }) => sum + len, 0),
  );
}
