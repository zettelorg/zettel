/** A piece of a title, and whether it is one the text was found in. */
export interface Piece {
  text: string;
  mark: boolean;
}

/**
 * A title cut at the ranges the index found: `marks` is a start and an end, then the next pair, as
 * offsets of the string. A range the title does not have, or one that goes back into the one
 * before, is left out: the title on screen may be newer than the index.
 */
export function marked(title: string, marks: readonly number[]): Piece[] {
  const pieces: Piece[] = [];
  let at = 0;
  for (let pair = 0; pair + 1 < marks.length; pair += 2) {
    const start = marks[pair] ?? 0;
    const end = Math.min(marks[pair + 1] ?? 0, title.length);
    if (start < at || end <= start) continue;
    if (start > at) pieces.push({ text: title.slice(at, start), mark: false });
    pieces.push({ text: title.slice(start, end), mark: true });
    at = end;
  }
  if (at < title.length) pieces.push({ text: title.slice(at), mark: false });
  return pieces;
}
