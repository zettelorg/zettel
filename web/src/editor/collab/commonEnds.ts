import { charactersOf } from "./characters";

/** So many units at the beginning and at the end of a text. */
export type Ends = readonly [start: number, end: number];

/**
 * Letters of which each is a character by itself beside another one of these: the usual scripts, and what
 * belongs to no letter before it. Between two of them a character ends, whatever stands around.
 */
const ALONE =
  /[\t\n -\u02ff\u0370-\u0482\u048a-\u052f\u05d0-\u05ea\u0620-\u064a\u1e00-\u1eff\u2010-\u2027\u3041-\u3096\u4e00-\u9fff\uac00-\ud7a3]/u;

/** Whether a character surely ends at a place. */
const isSafe = (text: string, at: number): boolean =>
  at <= 0 || at >= text.length || (ALONE.test(text.charAt(at - 1)) && ALONE.test(text.charAt(at)));

/** The units that both begin with. */
function sameUnits(old: string, now: string, most: number): number {
  const longest = Math.min(old.length, now.length, most);
  let at = 0;
  while (at < longest && old.charCodeAt(at) === now.charCodeAt(at)) at++;
  return at;
}

/** The same at their ends. */
function sameUnitsBehind(old: string, now: string, most: number): number {
  const longest = Math.min(old.length, now.length, most);
  let size = 0;
  while (
    size < longest &&
    old.charCodeAt(old.length - 1 - size) === now.charCodeAt(now.length - 1 - size)
  )
    size++;
  return size;
}

/** The first of some places, one after the other, at which a character surely ends in each of the texts. */
function firstSafe(at: number, step: 1 | -1, places: readonly ((at: number) => boolean)[]): number {
  let place = at;
  while (!places.every((isGood) => isGood(place))) place += step;
  return place;
}

/** How many units of whole characters both lists begin with, and no more than `most`. */
function sameCharacters(old: readonly string[], now: readonly string[], most: number): number {
  let size = 0;
  for (const [index, one] of old.entries()) {
    if (one !== now[index] || size + one.length > most) break;
    size += one.length;
  }
  return size;
}

const split = (text: string, from: number, to: number): string[] =>
  charactersOf(text.slice(from, to).split(""));

function startOf(old: string, now: string, most: number): number {
  const start = sameUnits(old, now, most);
  const both = [old, now].map((text) => (at: number) => isSafe(text, at));
  const from = firstSafe(start, -1, both);
  if (from === start) return start;
  const [before, after] = [old, now].map((text) =>
    split(text, from, firstSafe(start, 1, [(at) => isSafe(text, at)])),
  );
  return from + sameCharacters(before ?? [], after ?? [], start - from);
}

function endOf(old: string, now: string, most: number): number {
  const end = sameUnitsBehind(old, now, most);
  const isGood = (text: string) => (size: number) => isSafe(text, text.length - size);
  const from = firstSafe(end, -1, [old, now].map(isGood));
  if (from === end) return end;
  const [before, after] = [old, now].map((text) =>
    split(text, text.length - firstSafe(end, 1, [isGood(text)]), text.length - from).toReversed(),
  );
  return from + sameCharacters(before ?? [], after ?? [], end - from);
}

/**
 * What two texts begin with, and what they end with behind that, in whole characters, but no more than
 * `most`. This is asked at every key: **letters are compared where they stand, and only those around the
 * two places where the texts part are put together to characters**, however long the texts are.
 */
export function commonEnds(old: string, now: string, most: Ends): Ends {
  const start = startOf(old, now, most[0]);
  const left = Math.min(old.length, now.length) - start;
  return [start, endOf(old, now, Math.min(left, most[1]))];
}

/** The same by units, as the binding compares two texts. */
export function commonUnits(old: string, now: string): Ends {
  const start = sameUnits(old, now, Infinity);
  return [start, sameUnitsBehind(old, now, Math.min(old.length, now.length) - start)];
}
