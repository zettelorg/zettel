import * as Y from "yjs";

import { bodyOf } from "../../collab/body";
import { units as unitsOf } from "../../collab/inlineContent";
import { setAttributes } from "../../collab/inlinePieces";
import {
  collectLostContent,
  containerOf,
  type DeleteSet,
  type LostRun,
} from "../../collab/lostContent";
import { blockId, blocksOf, insertBelow, removeBlock } from "../../collab/blocks";
import { toHeldText } from "../../collab/rescue";

/** A UTF-16 unit, and the clock under which its author typed it. */
export interface Typed {
  clock: number;
  unit: string;
}

/** Text somebody deleted without having seen it, as the server knows it. */
export interface Unseen {
  /** The block that is made for it. Never changes, whatever becomes of the text. */
  id: string;
  /** Who wrote it. */
  client: number;
  /** In reading order. */
  units: Typed[];
  /** Page links among it. The server cannot put them back. */
  links: string;
  blockId: string | null;
  after: string | null;
  indent: number;
}

export const textOf = ({ units }: Pick<Unseen, "units">): string =>
  units.map(({ unit }) => unit).join("");

/** Page links and the like end a text, so what is behind one is a text of its own. */
function toUnseen(run: LostRun): Unseen[] {
  const { client, pieces, blockId: from, after, indent } = toHeldText(run);
  const links = JSON.stringify(pieces.filter(({ piece }) => piece.type === "node"));
  const texts: Unseen["units"][] = [[]];
  for (const { clock, piece } of pieces) {
    if (piece.type === "node") texts.push([]);
    else
      texts.at(-1)?.push(...piece.text.split("").map((unit, at) => ({ clock: clock + at, unit })));
  }
  return texts
    .filter((units, index) => index === 0 || units.length > 0)
    .map((units, index) => ({
      id: `r${client ?? 0}-${units[0]?.clock ?? 0}`,
      client: client ?? 0,
      units,
      links: index === 0 ? links : "[]",
      blockId: from,
      after,
      indent,
    }));
}

export interface Outcome {
  /** What the update deleted that its author did not name. */
  unseen: Unseen[];
  deleted: DeleteSet;
}

export function applyWatching(doc: Y.Doc, update: Uint8Array): Outcome {
  const unseen: Unseen[] = [];
  let deleted = Y.createDeleteSet();
  const { ds: explicit } = Y.decodeUpdate(update);
  const look = (transaction: Y.Transaction) => {
    if (transaction.local) return;
    const loss = { transaction, explicit, fragment: bodyOf(doc), isOurs: () => true };
    deleted = transaction.deleteSet;
    unseen.push(...collectLostContent(loss).flatMap(toUnseen));
  };
  doc.on("afterTransaction", look);
  Y.applyUpdate(doc, update);
  doc.off("afterTransaction", look);
  return { unseen, deleted };
}

/** Text that is back, and where its first unit was written. The others follow it. */
export interface Placed extends Unseen {
  written: Y.ID;
}

/** The name, with a number behind it if another block has it already. */
function freeName(name: string, blocks: readonly Y.XmlElement[]): string {
  const taken = new Set(blocks.map(blockId));
  let free = name;
  for (let number = 1; taken.has(free); number++) free = `${name}.${number}`;
  return free;
}

/**
 * Writes the text into a plain block of its own: below the live copy of its block, else where that
 * was, else at the end of the page.
 */
export function putBack(doc: Y.Doc, unseen: Unseen): Placed {
  const { id, blockId: from, after, indent } = unseen;
  const body = bodyOf(doc);
  const blocks = blocksOf(body);
  const named = (name: string | null) =>
    name === null ? undefined : blocks.find((block) => blockId(block) === name);
  const above = named(from) ?? (after === null ? null : (named(after) ?? blocks.at(-1) ?? null));
  const block = new Y.XmlElement("textBlock");
  insertBelow(body, above, block);
  setAttributes(block, { id: freeName(id, blocks), kind: "paragraph", indent });
  const content = new Y.XmlText();
  block.insert(0, [content]);
  const written = Y.createID(doc.clientID, Y.getState(doc.store, doc.clientID));
  content.insert(0, textOf(unseen));
  return { ...unseen, written };
}

/**
 * Takes away what was put back although its author had deleted it: the very letters that the server
 * wrote, whatever became of their block. That goes too when nothing else was ever written in it.
 * Returns what is left to correct.
 */
export function correct(
  doc: Y.Doc,
  placed: Placed,
  isErased: (client: number, clock: number) => boolean,
): Placed {
  const { client, clock } = placed.written;
  const gone = placed.units.flatMap((unit, at) =>
    unit.unit !== "" && isErased(placed.client, unit.clock) ? [at] : [],
  );
  if (gone.length === 0) return placed;
  const first = Y.getItem(doc.store, placed.written);
  doc.transact((transaction) => {
    const set = Y.createDeleteSet();
    set.clients.set(
      client,
      gone.map((at) => ({ clock: clock + at, len: 1 })),
    );
    Y.iterateDeletedStructs(transaction, set, (struct) => {
      if (struct instanceof Y.Item) struct.delete(transaction);
    });
    const text = first instanceof Y.Item && first.parent instanceof Y.XmlText ? first.parent : null;
    const element = text?._item && containerOf(text._item);
    if (element && unitsOf(element).length === 0) removeBlock(element);
  });
  // The others keep their places, by which they are found.
  const units = placed.units.map((unit, at) => (gone.includes(at) ? { ...unit, unit: "" } : unit));
  return { ...placed, units };
}
