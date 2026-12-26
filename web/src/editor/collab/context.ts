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

const isFirstHalf = (unit = ""): boolean => /^[\ud800-\udbff]$/.test(unit);
const isSecondHalf = (unit = ""): boolean => /^[\udc00-\udfff]$/.test(unit);

const isInsideEmoji = (units: readonly string[], at: number): boolean =>
  isFirstHalf(units[at - 1]) && isSecondHalf(units[at]);

/** So many units show a place to which they are not next. Fewer do if nothing else is there. */
const ENOUGH = 3;

/** Half an emoji at the far end does not count: many share their first half. */
const isTorn = (unit: string | undefined, step: 1 | -1): boolean =>
  step === 1 ? isFirstHalf(unit) : isSecondHalf(unit);

/** One letter next to a place says a little more than `ENOUGH` of them behind a gap. */
const GAP_DIVISOR = ENOUGH ** 2 + 0.5;

/** How many of the `wanted` units, the nearest first, are there going away from `at` by `step`. */
function runFrom(units: readonly string[], at: number, wanted: readonly string[], step: 1 | -1) {
  let run = 0;
  while (run < wanted.length && wanted[run] === units[at + step * run]) run++;
  return run > 0 && isTorn(wanted[run - 1], step) ? run - 1 : run;
}

/**
 * How much speaks for a place on one side of it. Some of what was near it may be gone, so what goes on
 * behind a gap counts too. Two letters in a row say more than two apart, and a space says little.
 */
function evidence(
  units: readonly string[],
  at: number,
  wanted: readonly string[],
  step: 1 | -1,
): number {
  const next = runFrom(units, at, wanted, step);
  const from = at + step * next;
  let beyond = 0;
  for (let index = next + 1; index < wanted.length; index++) {
    if (wanted[index] !== units[from]) continue;
    const run = runFrom(units, from, wanted.slice(index), step);
    const end = from + step * run;
    const isRest = run > 1 && (end === -1 || end === units.length);
    if (run >= ENOUGH || isRest) beyond = Math.max(beyond, run);
  }
  const isBlank = wanted.slice(0, next).every((unit) => unit === " ");
  return next ** 2 / (isBlank ? 2 : 1) + beyond ** 2 / GAP_DIVISOR;
}

export interface Match {
  at: number;
  /** Units right next to it that agree. */
  agreement: number;
}

/** The place in `units` that looks most like it, and of several the nearest. */
export function findPlace(units: readonly string[], context: Context): Match {
  const { after, offset } = context;
  const before = context.before.toReversed();
  const wanted = Math.min(offset, units.length);
  let best = { at: isInsideEmoji(units, wanted) ? wanted + 1 : wanted, score: 0 };
  for (let at = 0; at <= units.length; at++) {
    if (isInsideEmoji(units, at)) continue;
    const score = evidence(units, at - 1, before, -1) + evidence(units, at, after, 1);
    const isNearer = Math.abs(at - wanted) < Math.abs(best.at - wanted);
    if (score > best.score || (score > 0 && score === best.score && isNearer)) best = { at, score };
  }
  const { at } = best;
  return { at, agreement: runFrom(units, at - 1, before, -1) + runFrom(units, at, after, 1) };
}
