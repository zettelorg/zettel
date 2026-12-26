import { align, type Alignment } from "./align";

/** How far around a place its surroundings are compared. */
const REACH = 32;

/**
 * A place in a block by what is around it, so that it can be found in a copy which somebody has
 * edited since. One entry per inline unit: a UTF-16 unit, or an inline node.
 */
export interface Context {
  /** Units before the place, the last one next to it. */
  before: string[];
  after: string[];
  /** Units from the start of the block, for when the surroundings do not tell. */
  offset: number;
}

export const contextAt = (units: readonly string[], offset: number): Context => ({
  before: units.slice(Math.max(offset - REACH, 0), offset),
  after: units.slice(offset, offset + REACH),
  offset,
});

/** Joins the two halves of each emoji: many share their first half, and no place is inside one. */
function charactersOf(units: readonly string[]): string[] {
  const characters: string[] = [];
  for (const unit of units) {
    const last = characters.at(-1);
    const isSecondHalf = /^[\ud800-\udbff]$/.test(last ?? "") && /^[\udc00-\udfff]$/.test(unit);
    if (isSecondHalf) characters.push(`${characters.pop() ?? ""}${unit}`);
    else characters.push(unit);
  }
  return characters;
}

const isEmoji = (character: string): boolean => /^[\ud800-\udbff][\udc00-\udfff]$/.test(character);

/** An inline node is one unit, whatever stands for it. */
const sizeOf = (characters: readonly string[]): number =>
  characters.reduce((size, character) => size + (isEmoji(character) ? 2 : 1), 0);

/** What was right next to a place tells more than so many letters further away. */
const NEXT = 8;

/** The nearer to the place, the more. A space is everywhere, so finding one says little. */
const worthOf = (character: string, distance: number): number =>
  (/^\s$/.test(character) ? 0.25 : 1) * (1 + 2 / (1 + distance));

/** What is left on one side of a place. */
interface Trail {
  /** Where the nearest of it is. */
  found: number;
  /** How much stands together there, less what is missing between that and the place. Below 0 it is chance. */
  weight: number;
  /** Units right next to the place that are still there, one after the other. */
  agreement: number;
}

/** Follows the alignment away from the place. */
function follow(
  alignment: Alignment,
  characters: readonly string[],
  from: number,
  step: 1 | -1,
): Trail | null {
  let index = from;
  while (alignment[index] === null) index += step;
  const found = alignment[index];
  if (found === undefined || found === null) return null;
  let run = 0;
  while (alignment[index + step * run] === found + step * run) run += 1;
  const missing = Math.abs(index - from);
  const near = characters.slice(Math.min(from, from + step * (run - 1)));
  const agreement = missing === 0 ? sizeOf(near.slice(0, run)) : 0;
  const isNext = missing === 0 && !/^\s$/.test(characters[from] ?? "");
  return { found, weight: run - missing + (isNext ? NEXT : 0), agreement };
}

export interface Match {
  at: number;
  /** Units right next to it that agree. */
  agreement: number;
}

/** Where in `units` the place is now: next to what was next to it, or to what is left near it. */
export function findPlace(units: readonly string[], context: Context): Match {
  const present = charactersOf(units);
  const before = charactersOf(context.before);
  const wanted = [...before, ...charactersOf(context.after)];
  const worth = wanted.map((character, index) =>
    worthOf(character, index < before.length ? before.length - 1 - index : index - before.length),
  );
  const alignment = align(wanted, present, worth, context.offset - context.before.length);
  const left = follow(alignment, wanted, before.length - 1, -1);
  const right = follow(alignment, wanted, before.length, 1);
  let place = charactersOf(units.slice(0, context.offset)).length;
  if (left && left.weight >= (right?.weight ?? 0)) place = left.found + 1;
  else if (right && right.weight >= 0) place = right.found;
  const agreement =
    (left?.found === place - 1 ? left.agreement : 0) +
    (right?.found === place ? right.agreement : 0);
  return { at: sizeOf(present.slice(0, place)), agreement };
}
