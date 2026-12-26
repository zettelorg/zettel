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

/** A match that begins further into a title than this may be cut off by the end of its row. */
const FAR = 24;
/** How much of the title before the match is kept then, at most. */
const LEAD = 12;

/** The part of a title that a row shows, and where the marks are in it. */
export interface TitlePart {
  title: string;
  marks: readonly number[];
  /** The start of the title was left out. */
  cut: boolean;
}

/**
 * A title from a little before its first match on, when that match lies so far in that a row
 * could not show it: the row cuts a long title at its end, and would hide what was found. It
 * begins at the start of a word where one is near, and never inside a character.
 */
export function fromFirstMark(title: string, marks: readonly number[]): TitlePart {
  const [first] = marks;
  if (first === undefined || first <= FAR || first >= title.length) {
    return { title, marks, cut: false };
  }
  const earliest = first - LEAD;
  // The first word that begins no earlier than that, if one does before the match.
  const gap = title.indexOf(" ", earliest - 1);
  let from = gap === -1 || gap >= first ? earliest : gap + 1;
  // The second half of a pair belongs to the half before it.
  const code = title.charCodeAt(from);
  if (code >= 0xdc00 && code <= 0xdfff) from -= 1;
  return { title: title.slice(from), marks: marks.map((mark) => mark - from), cut: true };
}
