import type { Line } from "./lines";

/** How many lines a table in a text has before the way to all of them. */
export const FEW = 12;

/**
 * The lines of a table that stands in a text: the first ones, and below them what the person is at (`kept`) and the line for a
 * new row, which would be out of sight behind the rows that are left out. A name of a group without anything below it is no
 * use, so none is the last.
 */
export function few(
  lines: readonly Line[],
  kept: ReadonlySet<string>,
  most = FEW,
): readonly Line[] {
  if (lines.length <= most) return lines;
  const first = lines.slice(0, most);
  while (first.at(-1)?.is === "group") first.pop();
  const last = lines.at(-1);
  const ends = last?.is === "new" && last.set === lines[0]?.set ? last : null;
  const rest = lines.slice(first.length);
  return [...first, ...rest.filter((line) => line === ends || kept.has(line.key))];
}
