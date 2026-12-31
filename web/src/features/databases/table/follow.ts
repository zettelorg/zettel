import type { Line } from "./lines";

/** Whether a line is still what it was. A row that has been read meanwhile was one before. */
function isSame(was: Line | undefined, now: Line | undefined): boolean {
  if (was?.is === "missing") return now?.is === "row";
  if (was === undefined || was.is === "new") return now === undefined || now.is === "new";
  return now?.key === was.key;
}

/**
 * `count` lines from the one at `from` on, as they are `now`. They are found by a row that is known, and not by their
 * numbers: somebody can have put others above them. `null`: they are no longer the ones that were meant.
 */
export function followed(
  was: readonly Line[],
  now: readonly Line[],
  from: number,
  count: number,
): readonly Line[] | null {
  const isKnown = (line: Line) => line.is === "row" || line.is === "group";
  const before = was.slice(0, from + 1).findLastIndex(isKnown);
  const anchor = before < 0 ? was.findIndex(isKnown) : before;
  const place = was[anchor];
  const at = place === undefined ? 0 : now.findIndex(({ key }) => key === place.key);
  if (at < 0) return null;
  const start = place === undefined ? from : at + from - anchor;
  const those = Array.from({ length: count }, (_, index) => [
    was[from + index],
    now[start + index],
  ]);
  return start < 0 || those.some(([one, other]) => !isSame(one, other))
    ? null
    : now.slice(start, start + count);
}
