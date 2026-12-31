import type { Fragment, Mark, Node } from "@tiptap/pm/model";

/** A word, the space between two, a sign, or something in a line that is no text. */
export interface Piece {
  /** Two pieces with the same one are the same, whatever they look like. */
  key: string;
  /** Where it stands in its line, and how long it is. */
  at: number;
  size: number;
  /** A copy of it alone, with its marks. */
  node: Node;
}

const WORDS = /\s+|[\p{L}\p{N}\p{M}_]+|./gsu;

/** An inline node by what it names. A mention has an id of its own as well, which says nothing about whom it names. */
function nameOf({ type, attrs }: Node): string {
  const { id: _own, ...named } = attrs;
  return `${type.name} ${JSON.stringify(named)}`;
}

export function piecesOf(line: Fragment): Piece[] {
  const pieces: Piece[] = [];
  line.forEach((node, offset) => {
    if (!node.isText) {
      pieces.push({ key: nameOf(node), at: offset, size: node.nodeSize, node });
      return;
    }
    for (const { 0: words, index } of (node.text ?? "").matchAll(WORDS)) {
      pieces.push({
        key: `text ${words}`,
        at: offset + index,
        size: words.length,
        node: node.cut(index, index + words.length),
      });
    }
  });
  return pieces;
}

/** A stretch of the old pieces, and what stands in its place. Both can be empty. */
export interface Change {
  from: number;
  to: number;
  pieces: readonly Piece[];
}

/** What two lines have in common, and what is different between that. */
export interface Compared {
  /** The places of the pieces that stay: in the old line and in the new one. */
  kept: readonly (readonly [number, number])[];
  /** From the first to the last. */
  changes: readonly Change[];
}

/** More than this is compared as one: the time grows with the length of one line times that of the other. */
const MOST = 4_000_000;

const same = (one: Piece | undefined, other: Piece | undefined): boolean =>
  one !== undefined && one.key === other?.key;

/** How long the longest row is that both have from two places on. */
function lengthsOf(old: readonly Piece[], now: readonly Piece[]): (a: number, b: number) => number {
  const width = now.length + 1;
  const lengths = new Uint32Array((old.length + 1) * width);
  const at = (a: number, b: number) => lengths[a * width + b] ?? 0;
  for (let a = old.length - 1; a >= 0; a--) {
    for (let b = now.length - 1; b >= 0; b--) {
      lengths[a * width + b] = same(old[a], now[b])
        ? at(a + 1, b + 1) + 1
        : Math.max(at(a + 1, b), at(a, b + 1));
    }
  }
  return at;
}

/** The longest row of pieces that both have, by their places. */
function common(old: readonly Piece[], now: readonly Piece[]): [number, number][] {
  if (old.length * now.length > MOST) return [];
  const at = lengthsOf(old, now);
  const found: [number, number][] = [];
  let [a, b] = [0, 0];
  while (a < old.length && b < now.length) {
    if (same(old[a], now[b])) found.push([a++, b++]);
    else if (at(a + 1, b) >= at(a, b + 1)) a++;
    else b++;
  }
  return found;
}

/** Compares two lines by their words, so that a word that is in both stays the one that it is. */
export function compare(old: readonly Piece[], now: readonly Piece[]): Compared {
  let first = 0;
  while (same(old[first], now[first])) first++;
  let last = 0;
  const shorter = Math.min(old.length, now.length) - first;
  while (last < shorter && same(old.at(-1 - last), now.at(-1 - last))) last++;
  const middle = common(old.slice(first, old.length - last), now.slice(first, now.length - last));
  const kept: [number, number][] = [
    ...Array.from({ length: first }, (_, at): [number, number] => [at, at]),
    ...middle.map(([a, b]): [number, number] => [a + first, b + first]),
    ...Array.from({ length: last }, (_, at): [number, number] => [
      old.length - last + at,
      now.length - last + at,
    ]),
  ];
  const changes: Change[] = [];
  let [a, b] = [0, 0];
  for (const [nextOld, nextNow] of [...kept, [old.length, now.length] as const]) {
    if (nextOld > a || nextNow > b)
      changes.push({ from: a, to: nextOld, pieces: now.slice(b, nextNow) });
    [a, b] = [nextOld + 1, nextNow + 1];
  }
  return { kept, changes };
}

/** What only the page knows of its words, and a suggestion never says. */
const OWN = new Set(["color", "comment"]);

/** The marks that a kept word loses and gets, to look as the suggestion has it. */
export function marksToChange(
  old: readonly Mark[],
  now: readonly Mark[],
): { gone: Mark[]; more: Mark[] } {
  return {
    gone: old.filter((mark) => !OWN.has(mark.type.name) && !mark.isInSet(now)),
    more: now.filter((mark) => !OWN.has(mark.type.name) && !mark.isInSet(old)),
  };
}
