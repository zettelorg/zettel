import type { Fragment, Mark, Node } from "@tiptap/pm/model";
import type { Transaction } from "@tiptap/pm/state";

import { compare, marksToChange, type Piece, piecesOf, sharedOwn, withMarks } from "./pieces";

/**
 * Changes what stands in a line, or in a table, into what a suggestion says. **A word that stays is the same
 * letters**: with its comment, its colour and the mention that it is, and for whoever types beside it meanwhile.
 * What takes the place of words has the comments and the colours that all of these had.
 */

/** What is changed: its content, and where that begins on the page. */
export interface Stretch {
  at: number;
  content: Fragment;
}

/** What new words at this place have of the page: that of the words that go, or of those on both sides. */
function ownAt(before: readonly Piece[], from: number, to: number): Mark[] {
  if (to > from) return sharedOwn(before.slice(from, to));
  const [left, right] = [before[from - 1], before[from]];
  return left && right ? sharedOwn([left, right]) : [];
}

/** A word that stays gets the marks that the suggestion has on it. */
function changeMarks(tr: Transaction, at: number, piece: Piece, wanted: Piece): void {
  const { gone, more } = marksToChange(piece.node.marks, wanted.node.marks);
  const [start, end] = [at + piece.at, at + piece.at + piece.size];
  for (const mark of gone) tr.removeMark(start, end, mark);
  for (const mark of more) tr.addMark(start, end, mark);
}

/** From its end on, so that no place before it moves. `own`: what everything that is marked shares. */
export function changeLine(
  tr: Transaction,
  { at, content }: Stretch,
  now: Fragment,
  own: readonly Mark[],
): void {
  const [before, after] = [piecesOf(content), piecesOf(now)];
  const { kept, changes } = compare(before, after);
  const takesMarks = tr.doc.resolve(at).parent.type.spec.marks !== "";
  for (const [a, b] of kept) {
    const [piece, wanted] = [before[a], after[b]];
    if (piece && wanted) changeMarks(tr, at, piece, wanted);
  }
  const placeOf = (n: number): number => at + (before[n]?.at ?? content.size);
  for (const { from, to, pieces } of changes.toReversed()) {
    const marks = takesMarks ? [...own, ...ownAt(before, from, to)] : [];
    const nodes = pieces.map(({ node }) => withMarks(node, marks));
    if (nodes.length === 0) tr.delete(placeOf(from), placeOf(to));
    else tr.replaceWith(placeOf(from), placeOf(to), nodes);
  }
}

const isSameKind = (old: Node, now: Node): boolean =>
  old.type === now.type &&
  ["colspan", "rowspan"].every((name) => (old.attrs[name] ?? 1) === (now.attrs[name] ?? 1));

/** A table of the same shape is changed cell by cell. Any other is another table. */
export function changeTable(
  tr: Transaction,
  { at, content }: Stretch,
  now: Node,
  own: readonly Mark[],
): void {
  if (now.inlineContent) {
    changeLine(tr, { at, content }, now.content, own);
    return;
  }
  const isSameShape =
    content.childCount === now.childCount &&
    content.content.every((child, n) => isSameKind(child, now.child(n)));
  if (!isSameShape) {
    tr.replaceWith(at, at + content.size, now.content);
    return;
  }
  const places: number[] = [];
  content.forEach((_child, offset) => places.push(at + offset + 1));
  for (let n = content.childCount - 1; n >= 0; n--)
    changeTable(tr, { at: places[n] ?? at, content: content.child(n).content }, now.child(n), own);
}
