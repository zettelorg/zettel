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

/**
 * How many units on both sides of `at` are those of the context. Half an emoji does not count: many
 * share their first half.
 */
function agreement(units: readonly string[], { before, after }: Context, at: number): number {
  let left = 0;
  while (left < before.length && left < at && before.at(-1 - left) === units[at - 1 - left]) left++;
  let right = 0;
  while (right < after.length && after[right] === units[at + right]) right++;
  if (left > 0 && isSecondHalf(before.at(-left))) left--;
  if (isFirstHalf(after[right - 1])) right--;
  return left + right;
}

export interface Match {
  at: number;
  /** Units around it that agree. */
  agreement: number;
}

/** The place in `units` that looks most like it, and of several the nearest. */
export function findPlace(units: readonly string[], context: Context): Match {
  const wanted = Math.min(context.offset, units.length);
  let best: Match = { at: isInsideEmoji(units, wanted) ? wanted + 1 : wanted, agreement: 0 };
  for (let at = 0; at <= units.length; at++) {
    const found = isInsideEmoji(units, at) ? 0 : agreement(units, context, at);
    const isNearer = Math.abs(at - wanted) < Math.abs(best.at - wanted);
    if (found > best.agreement || (found > 0 && found === best.agreement && isNearer)) {
      best = { at, agreement: found };
    }
  }
  return best;
}
