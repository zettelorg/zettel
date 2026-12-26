import * as Y from "yjs";

import { bodyOf } from "../../collab/body";
import { units as unitsOf } from "../../collab/inlineContent";
import { setAttributes } from "../../collab/inlinePieces";
import { collectLostContent, type DeleteSet, type LostRun } from "../../collab/lostContent";
import { blockId, blocksOf, insertBelow } from "../../collab/blocks";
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

/**
 * Writes the text into a plain block of its own: below the live copy of its block, else where that
 * was, else at the end of the page. Does nothing when a block of that name is there already.
 */
export function putBack(doc: Y.Doc, unseen: Unseen): void {
  const { id, blockId: from, after, indent } = unseen;
  const body = bodyOf(doc);
  const blocks = blocksOf(body);
  const named = (name: string | null) =>
    name === null ? undefined : blocks.find((block) => blockId(block) === name);
  if (named(id)) return;
  const above = named(from) ?? (after === null ? null : (named(after) ?? blocks.at(-1) ?? null));
  const block = new Y.XmlElement("textBlock");
  insertBelow(body, above, block);
  setAttributes(block, { id, kind: "paragraph", indent });
  const content = new Y.XmlText();
  block.insert(0, [content]);
  content.insert(0, textOf(unseen));
}

/**
 * Takes out of a block that was put back what its author had deleted after all, unless somebody has
 * worked on it since. Returns what is left to correct.
 */
export function correct(
  doc: Y.Doc,
  placed: Unseen,
  isErased: (client: number, clock: number) => boolean,
): Unseen {
  const units = placed.units.filter(({ clock }) => !isErased(placed.client, clock));
  const corrected = { ...placed, units };
  if (units.length === placed.units.length) return placed;
  const body = bodyOf(doc);
  // A page can have made one of the same name for what its author wrote since.
  const block = blocksOf(body).find(
    (one) => blockId(one) === placed.id && one._item?.id.client === doc.clientID,
  );
  const content = block?.get(0);
  if (!block || !(content instanceof Y.XmlText)) return corrected;
  if (unitsOf(block).join("") !== textOf(placed)) return corrected;
  if (units.length === 0) body.delete(body.toArray().indexOf(block));
  else {
    // Only that. If the rest was written again, what arrives for it now would lose its place.
    for (const [at, { clock }] of [...placed.units.entries()].toReversed()) {
      if (isErased(placed.client, clock)) content.delete(at, 1);
    }
  }
  return corrected;
}
