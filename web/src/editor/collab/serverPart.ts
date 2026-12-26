import * as Y from "yjs";

import { blockId, elementIn } from "./blocks";
import { units } from "./inlineContent";
import { type InlinePiece, itemsOf, lastAttribute, sizeOfAll } from "./inlinePieces";
import type { LostPiece, LostText } from "./lostContent";

/** A character of a run, or an inline node. An emoji is one character of two units. */
interface Part {
  clock: number;
  /** `null` for an inline node, which the server cannot put back. */
  char: string | null;
  piece: InlinePiece;
}

function* partsOf(pieces: readonly LostPiece[]): Generator<Part> {
  for (const { clock, piece } of pieces) {
    if (piece.type === "node") {
      yield { clock, char: null, piece };
      continue;
    }
    let at = clock;
    for (const char of piece.text) {
      yield { clock: at, char, piece: { ...piece, text: char } };
      at += char.length;
    }
  }
}

/** A character with the unit at which it ends in its block. */
interface Placed {
  char: string;
  end: number;
}

/** The characters of a block. */
function charactersOf(units: readonly string[]): Placed[] {
  const chars: Placed[] = [];
  for (const [index, unit] of units.entries()) {
    const last = chars.at(-1);
    if (last && /^[\ud800-\udbff]$/.test(last.char))
      Object.assign(last, { char: last.char + unit, end: index + 1 });
    else chars.push({ char: unit, end: index + 1 });
  }
  return chars;
}

/** What whoever made the block wrote in it, also what is deleted since. */
function writtenByMaker(block: Y.XmlElement): Placed[] {
  const maker = block._item?.id.client;
  const written: Placed[] = [];
  let live = 0;
  for (const child of itemsOf(block)) {
    const type = child.content instanceof Y.ContentType ? child.content.type : null;
    if (!(type instanceof Y.XmlText)) {
      if (!child.deleted) live += 1;
      continue;
    }
    for (const { id, content, deleted } of itemsOf(type)) {
      if (!(content instanceof Y.ContentString)) continue;
      for (const char of content.str) {
        if (!deleted) live += char.length;
        if (id.client === maker) written.push({ char, end: live });
      }
    }
  }
  return written;
}

/**
 * What the server wrote in the block, and not what others have added since. When somebody has moved
 * the block, all of it is theirs, and the block they copied it from has less text.
 */
function writtenByServer(home: Y.XmlElement): Placed[] {
  const { parent } = home;
  const named = parent instanceof Y.XmlFragment ? [...itemsOf(parent)] : [];
  const others = named.flatMap((item) => {
    const block = elementIn(item);
    if (!block || block === home) return [];
    return lastAttribute(block, "id") === blockId(home) ? [writtenByMaker(block)] : [];
  });
  const [least] = others
    .filter(({ length }) => length > 0)
    .toSorted((one, other) => one.length - other.length);
  const own = writtenByMaker(home);
  if (!least || least.length >= own.length) return own;
  // Where that is now has to be looked for.
  const present = charactersOf(units(home));
  let next = 0;
  return least.map(({ char }) => {
    const found = present.findIndex((other, index) => index >= next && other.char === char);
    if (found !== -1) next = found + 1;
    return { char, end: present[next - 1]?.end ?? 0 };
  });
}

/** Whether the characters are all in the block, in this order. */
function areIn(chars: readonly string[], block: readonly { char: string }[]): boolean {
  let next = 0;
  for (const { char } of block) if (char === chars[next]) next += 1;
  return next === chars.length;
}

/**
 * The clock up to which the server had the text it put back. What somebody types is stored in the
 * order they typed it, so the server had the first characters by clock, wherever they are in the
 * text. The server may have had more than this run: its author can have erased some of it meanwhile.
 */
function storedUpTo(parts: readonly Part[], block: readonly { char: string }[]): number {
  const text = parts.filter(({ char }) => char !== null);
  const clocks = text.map(({ clock }) => clock).toSorted((a, b) => a - b);
  let known = 0;
  let unknown = clocks.length + 1;
  while (unknown - known > 1) {
    const middle = Math.floor((known + unknown) / 2);
    const limit = clocks[middle - 1] ?? 0;
    const chars = text.flatMap(({ clock, char }) =>
      char !== null && clock <= limit ? [char] : [],
    );
    if (areIn(chars, block)) known = middle;
    else unknown = middle;
  }
  return clocks[known - 1] ?? -1;
}

/** Something to insert, at a unit of a block. */
export interface Insertion {
  at: number;
  pieces: LostPiece[];
}

/**
 * What the server left out of a block it made for these pieces, because it could not have it or did
 * not have it yet, each part at its place in that block.
 */
function missingFrom(home: Y.XmlElement, pieces: readonly LostPiece[]): Insertion[] {
  const parts = [...partsOf(pieces)];
  const block = writtenByServer(home);
  const limit = storedUpTo(parts, block);
  const missing: Insertion[] = [];
  let next = 0;
  for (const { clock, char, piece } of parts) {
    if (char !== null && clock <= limit) {
      next = block.findIndex((other, index) => index >= next && other.char === char) + 1;
      continue;
    }
    const at = block[next - 1]?.end ?? 0;
    if (missing.at(-1)?.at !== at) missing.push({ at, pieces: [] });
    missing.at(-1)?.pieces.push({ clock, piece });
  }
  return missing;
}

/** The text of a run up to each inline node: the server puts every such part into its own block. */
function splitAtNodes(pieces: readonly LostPiece[]): LostPiece[][] {
  const parts: LostPiece[][] = [[]];
  for (const [index, lost] of pieces.entries()) {
    const isNext = lost.piece.type === "text" && pieces[index - 1]?.piece.type === "node";
    if (isNext && index > 1) parts.push([]);
    parts.at(-1)?.push(lost);
  }
  return parts;
}

const isAmong = (clock: number, ranges: readonly (readonly [number, number])[]): boolean =>
  ranges.some(([start, length]) => clock >= start && clock < start + length);

/** The blocks that the server made for text of that client, by the clock each is named after. */
function madeByServer(blocks: readonly Y.XmlElement[], client: number | null) {
  return blocks.flatMap((home) => {
    const [, author, clock] = /^r(\d+)-(\d+)/.exec(blockId(home) ?? "") ?? [];
    return author !== undefined && Number(author) === client
      ? [{ home, clock: Number(clock) }]
      : [];
  });
}

/**
 * What is still missing of a run that the server has put back, or a part of it, beside that. Nothing
 * when the server has not.
 */
export function placesBesideServer(
  blocks: readonly Y.XmlElement[],
  { client, pieces, erased }: LostText,
): { home: Y.XmlElement; insertions: Insertion[] }[] {
  const made = madeByServer(blocks, client);
  const places: { home: Y.XmlElement | null; pieces: LostPiece[] }[] = [];
  for (const part of splitAtNodes(pieces)) {
    const clocks = part.map(({ clock, piece }) => [clock, sizeOfAll([piece])] as const);
    const isTaken = (block: Y.XmlElement) => places.some(({ home }) => home === block);
    const own =
      made.find(({ clock }) => isAmong(clock, clocks)) ??
      made.find(({ home, clock }) => isAmong(clock, erased) && !isTaken(home));
    const last = places.at(-1);
    // A part without a block belongs to its neighbour's.
    if (last && (!own || !last.home)) {
      last.pieces.push(...part);
      last.home ??= own?.home ?? null;
    } else places.push({ home: own?.home ?? null, pieces: part });
  }
  return places.flatMap(({ home, pieces: own }) =>
    home ? [{ home, insertions: missingFrom(home, own) }] : [],
  );
}
