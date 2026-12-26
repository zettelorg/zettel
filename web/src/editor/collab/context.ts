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

/** Written without spaces between words, so that one character can be a word. */
const DENSE =
  /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}\p{Script=Lao}\p{Script=Khmer}\p{Script=Myanmar}]/u;

/** A letter or a digit of a word that has more of them. */
const isInWord = (character = ""): boolean =>
  /^[\p{L}\p{N}\p{M}]$/u.test(character) && !DENSE.test(character);

/** Fewer letters or spaces than that are found anywhere. */
const TELLING = 3;

/** What is left on one side of a place. */
interface Trail {
  /** Where the nearest of it is. */
  found: number;
  /** So many characters between that and the place are gone. */
  missing: number;
  /** What stands together there, the nearest first. */
  run: string[];
}

/** Everything on one side that stands together in both texts, the nearest first. */
function trailsOn(
  alignment: Alignment,
  wanted: readonly string[],
  first: number,
  step: 1 | -1,
): Trail[] {
  const trails: Trail[] = [];
  for (const [index, character] of wanted.entries()) {
    const found = alignment[first + step * index] ?? null;
    if (found === null) continue;
    const last = trails.at(-1);
    const isNext =
      last?.missing === index - (last?.run.length ?? 0) &&
      found === last.found + step * last.run.length;
    if (isNext) last.run.push(character);
    else trails.push({ found, missing: index, run: [character] });
  }
  return trails;
}

/** Whether it shows a place, and is not there by chance. */
function isTelling({ run }: Trail, wanted: readonly string[]): boolean {
  const isRare = (character: string) => !isInWord(character) && !/^[\s\p{P}]$/u.test(character);
  return run.length >= TELLING || run.length === wanted.length || run.some(isRare);
}

/**
 * The nearest trail that shows the place. What is right next to it does if more of it follows. One that
 * is far away does if it is most of the `size` characters that the block has now.
 */
function follow(trails: readonly Trail[], wanted: readonly string[], size: number): Trail | null {
  const [next] = trails;
  const telling = trails.find(
    (trail) =>
      isTelling(trail, wanted) &&
      (trail.run.length >= trail.missing || trail.run.length * 2 > size),
  );
  const isComplete = trails.reduce((sum, { run }) => sum + run.length, 0) === wanted.length;
  if (next && isComplete) return next;
  return telling && next?.missing === 0 ? next : (telling ?? null);
}

function weightOf({ missing, run }: Trail): number {
  const isNext = missing === 0 && !/^\s$/.test(run[0] ?? "");
  return run.length - missing + (isNext ? NEXT : 0);
}

/** The place itself, or the end of the word that somebody else has written there. */
function outsideWord(present: readonly string[], place: number): number {
  let end = place;
  while (isInWord(present[end - 1]) && isInWord(present[end])) end += 1;
  return end;
}

export interface Match {
  at: number;
  /** Units right next to it that agree. */
  agreement: number;
}

/** How much of a side is still right next to the place. */
const agreementOn = ([next]: readonly Trail[], neighbour: number): number =>
  next?.missing === 0 && next.found === neighbour ? sizeOf(next.run) : 0;

/**
 * Where in `units` the place is now: next to what was next to it, or to what is left near it. If nothing
 * is, at the end, or at the start if it was there. Never inside a word that it was not in before.
 */
export function findPlace(units: readonly string[], context: Context): Match {
  const present = charactersOf(units);
  const before = charactersOf(context.before).toReversed();
  const after = charactersOf(context.after);
  const wanted = [...before.toReversed(), ...after];
  const worth = [...before.map(worthOf).toReversed(), ...after.map(worthOf)];
  const alignment = align(wanted, present, worth, context.offset - context.before.length);
  const sides = {
    left: trailsOn(alignment, before, before.length - 1, -1),
    right: trailsOn(alignment, after, before.length, 1),
  };
  const [left, right] = [
    follow(sides.left, before, present.length),
    follow(sides.right, after, present.length),
  ];
  const atWorst = before.length === 0 && after.length > 0 ? 0 : present.length;
  const isLeft = left && weightOf(left) >= (right ? weightOf(right) : -Infinity);
  let place = isLeft ? left.found + 1 : (right?.found ?? atWorst);
  const isBetween = [left, right].every((trail) => trail?.missing === 0);
  if (!isBetween) place = outsideWord(present, place);
  const agreement = agreementOn(sides.left, place - 1) + agreementOn(sides.right, place);
  return { at: sizeOf(present.slice(0, place)), agreement };
}
