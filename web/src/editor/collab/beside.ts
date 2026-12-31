import * as Y from "yjs";

import { isAlive } from "./changes";
import { type Context, isRare } from "./context";
import { placeIn } from "./inlineContent";
import { everythingIn, inlineNodeIn, nameOf } from "./inlinePieces";
import type { Lineage } from "./lineage";
import { containerOf } from "./lostContent";

/** What stood on both sides of a place, letter by letter, the nearest first. Said by where each was written. */
export interface Beside {
  before: readonly Y.ID[];
  after: readonly Y.ID[];
}

export const nowhere: Beside = { before: [], after: [] };

/** A place in a block or a cell, in units from its start. */
export interface Spot {
  home: Y.XmlElement;
  at: number;
}

/** A place that was found by the letters that were beside it. */
export interface Found extends Spot {
  /** So many letters nearer to it are gone. */
  distance: number;
  /** Whether the letter there was written again, so that this is another place than before. */
  isCopy: boolean;
}

/** The letters around a place in a block, by where they were written. */
export function besideAt(home: Y.XmlElement, offset: number, reach: number): Beside {
  const [before, after]: [Y.ID[], Y.ID[]] = [[], []];
  let at = 0;
  for (const { item, ...written } of everythingIn(home)) {
    if (!isAlive(item)) continue;
    const size = written.node ? 1 : written.text.length;
    const from = Math.max(offset - reach - at, 0);
    for (let unit = from; unit < size && at + unit < offset + reach; unit++) {
      const id = Y.createID(item.id.client, item.id.clock + (written.node ? 0 : unit));
      (at + unit < offset ? before : after).push(id);
    }
    at += size;
  }
  return { before: before.reverse(), after };
}

/** Where the letter with this clock is, if it is on the page. */
function spotOf(doc: Y.Doc, id: Y.ID): Spot | null {
  const item = Y.getItem(doc.store, id);
  const home = item instanceof Y.Item && isAlive(item) ? containerOf(item) : null;
  if (!home) return null;
  let at = 0;
  for (const { item: one, ...written } of everythingIn(home)) {
    if (one === item) return { home, at: at + (inlineNodeIn(one) ? 0 : id.clock - one.id.clock) };
    if (isAlive(one)) at += written.node ? 1 : written.text.length;
  }
  return null;
}

/** The nearest letter of one side that is still on the page, wherever it is, with all of its places. */
interface Nearest {
  distance: number;
  places: (Spot & { isCopy: boolean })[];
}

const isNodeAt = (doc: Y.Doc, id: Y.ID): boolean => {
  const item = Y.getItem(doc.store, id);
  return item instanceof Y.Item && inlineNodeIn(item) !== null;
};

function nearestOf(ids: readonly Y.ID[], lineage: Lineage, doc: Y.Doc): Nearest | null {
  for (const [distance, id] of ids.entries()) {
    const places = lineage.placesOf(id).flatMap((copy) => {
      // In code a page link is its address, of which only the first letter is known as the copy.
      if (isNodeAt(doc, id) !== isNodeAt(doc, copy)) return [];
      const spot = spotOf(doc, copy);
      return spot ? [{ ...spot, isCopy: !Y.compareIDs(copy, id) }] : [];
    });
    if (places.length > 0) return { distance, places };
  }
  return null;
}

/**
 * Where a place is now: behind the letter that was in front of it, or in front of the one behind it, whichever is
 * nearer. Of several copies the one in the block with this name, or else the one that has both. `null` when nothing is
 * left of what was around it.
 */
export function findBeside(
  { before, after }: Beside,
  { lineage, doc, name }: { lineage: Lineage; doc: Y.Doc; name: string | null },
): Found | null {
  const [left, right] = [nearestOf(before, lineage, doc), nearestOf(after, lineage, doc)];
  const isLeft = left !== null && (right === null || left.distance <= right.distance);
  const [near, other] = isLeft ? [left, right] : [right, left];
  const hasBoth = ({ home }: Spot) => other?.places.some((one) => one.home === home) === true;
  const isSame = ({ home }: Spot) => name !== null && nameOf(home) === name;
  const place = near?.places.find(isSame) ?? near?.places.find(hasBoth) ?? near?.places[0];
  if (!near || !place) return null;
  return { ...place, at: place.at + (isLeft ? 1 : 0), distance: near.distance };
}

/** How much of the text around a place has gone with one change. */
export interface Torn {
  /** So many letters in a row, on both sides together. */
  letters: number;
  /** Whether nothing is left of the line. */
  isAll: boolean;
}

/** So many letters in a row are a text, and not chance. */
export const TELLING = 8;
/** So many are, if they are all that has gone: the same change has taken them away and written them. */
export const TELLING_PART = 3;

/**
 * How many letters in a row have to be the same in another line for that to be where the text went. Most of what has
 * gone from beside the place, and half of it if nothing is left of its own line. A full stop alone is in every line.
 */
export function leastOf({ letters, isAll }: Torn, { before, after }: Context): number {
  const beside = [before.at(-1), after[0]];
  const canBeOne = isAll || beside.some((unit) => unit !== undefined && isRare(unit));
  const part = Math.ceil(isAll ? letters / 2 : (letters * 2) / 3);
  const wanted = Math.max(Math.min(letters, TELLING_PART), part);
  return Math.min(TELLING, Math.max(canBeOne ? 1 : TELLING_PART, wanted));
}

/**
 * The same by what the text says. A program does not write what it moves in one piece, and leaves out a space where
 * it divides a line, and whoever goes on typing beside it sends both at once, so nobody knows its letters again.
 */
export function findText(
  context: Context,
  homes: Iterable<Y.XmlElement>,
  least: number,
): Spot | null {
  let best: { spot: Spot; agreement: number } | null = null;
  for (const home of homes) {
    const { at, agreement } = placeIn(home, context);
    if (agreement >= least && agreement > (best?.agreement ?? 0)) {
      best = { spot: { home, at }, agreement };
    }
  }
  return best?.spot ?? null;
}
