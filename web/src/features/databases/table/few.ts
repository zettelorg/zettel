import type { Line } from "./lines";

/** How many lines a table in a text has before the way to all of them. */
export const FEW = 12;

/**
 * The lines of a table that stands in a text: the first ones, and below them what the person is at (`kept`) and the line for a
 * new row, which would be out of sight behind the rows that are left out. Where that cuts a group off right below its name, the
 * name goes as well. That of a folded or empty group is all there is of it, and stays: it is how somebody unfolds it.
 */
export function few(
  lines: readonly Line[],
  kept: ReadonlySet<string>,
  most = FEW,
): readonly Line[] {
  if (lines.length <= most) return lines;
  const first = lines.slice(0, most);
  const end = first.at(-1);
  if (end?.is === "group" && lines[first.length]?.set === end.set) first.pop();
  const last = lines.at(-1);
  const ends = last?.is === "new" && last.set === lines[0]?.set ? last : null;
  const rest = lines.slice(first.length);
  // Each row stands below the name of its group, or it would look like one of the group above.
  const named = new Set(rest.filter(({ key }) => kept.has(key)).map(({ set }) => set));
  const stays = (line: Line) =>
    line === ends || kept.has(line.key) || (line.is === "group" && named.has(line.set));
  return [...first, ...rest.filter(stays)];
}
