import { Fragment, type Mark, type Node } from "@tiptap/pm/model";
import { Transform } from "@tiptap/pm/transform";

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
function changeMarks(tr: Transform, at: number, piece: Piece, wanted: Piece): void {
  const { gone, more } = marksToChange(piece.node.marks, wanted.node.marks);
  const [start, end] = [at + piece.at, at + piece.at + piece.size];
  for (const mark of gone) tr.removeMark(start, end, mark);
  for (const mark of more) tr.addMark(start, end, mark);
}

/** From its end on, so that no place before it moves. `own`: what everything that is marked shares. */
export function changeLine(
  tr: Transform,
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

const SPANS = ["colspan", "rowspan"];

const isSameKind = (old: Node, now: Node): boolean =>
  old.type === now.type && SPANS.every((name) => (old.attrs[name] ?? 1) === (now.attrs[name] ?? 1));

const wordsOf = (node: Node): string[] =>
  node.inlineContent
    ? piecesOf(node.content).map(({ key }) => key)
    : node.children.flatMap((child) => [child.type.name, ...wordsOf(child)]);

/** The rows of a table, or the cells of a row, each known by what it says. */
function partsOf(content: Fragment): Piece[] {
  const parts: Piece[] = [];
  content.forEach((node, at) => {
    const key = JSON.stringify([
      node.type.name,
      SPANS.map((name): unknown => node.attrs[name] ?? 1),
      wordsOf(node),
    ]);
    parts.push({ key, at, size: node.nodeSize, node });
  });
  return parts;
}

type Pair = readonly [number, number];

/** Of what is not the same: which of the old ones each new one was, by how many words they share. */
function alike(
  old: readonly Piece[],
  now: readonly Piece[],
  [first, end]: Pair,
  at: number,
): Pair[] {
  const pairs: Pair[] = [];
  let next = first;
  for (const [n, piece] of now.entries()) {
    const words = new Set(wordsOf(piece.node));
    const left = old
      .slice(next, end)
      .flatMap(({ node }, k) =>
        isSameKind(node, piece.node)
          ? [{ k: next + k, shared: wordsOf(node).filter((word) => words.has(word)).length }]
          : [],
      );
    const [best] = left.toSorted((a, b) => b.shared - a.shared);
    if (!best) continue;
    pairs.push([best.k, at + n]);
    next = best.k + 1;
  }
  return pairs;
}

/** The old rows or cells that stay, and what each becomes. Those that say the same come first. */
function pairsOf(before: readonly Piece[], after: readonly Piece[]): Pair[] {
  const { kept, changes } = compare(before, after);
  const pairs = changes.flatMap(({ from, to, pieces }) => {
    const [first] = pieces;
    return first ? alike(before, pieces, [from, to], after.indexOf(first)) : [];
  });
  return [...kept, ...pairs].toSorted(([a], [b]) => a - b);
}

/** A row that has moved is the one that it was, with all that only the page knows of it. */
function moved(piece: Piece, gone: Set<Piece>, own: readonly Mark[]): Node {
  const old = [...gone].find(({ key }) => key === piece.key);
  // Whatever says the same once more is a copy.
  if (old) gone.delete(old);
  return old ? rebuilt(old.node, piece.node, own) : withOwn(piece.node, own);
}

/** The old node with what stands in the new one: for what cannot stay where it is. */
export function rebuilt(old: Node, now: Node, own: readonly Mark[]): Node {
  if (old.isLeaf) return old;
  const tr = new Transform(old);
  changeTable(tr, { at: 0, content: old.content }, now, own);
  return tr.doc;
}

/** The same node with what the words that it takes the place of shared. */
export function withOwn(node: Node, own: readonly Mark[]): Node {
  if (node.isInline) return withMarks(node, own);
  if (node.isLeaf || node.type.spec.marks === "") return node;
  return node.copy(Fragment.fromArray(node.children.map((child) => withOwn(child, own))));
}

/** Changes a line, or a table row by row and cell by cell, so that one row more takes nothing from the others. */
export function changeTable(
  tr: Transform,
  { at, content }: Stretch,
  now: Node,
  own: readonly Mark[],
): void {
  if (now.inlineContent) {
    changeLine(tr, { at, content }, now.content, own);
    return;
  }
  const [before, after] = [partsOf(content), partsOf(now.content)];
  const pairs = pairsOf(before, after);
  const gone = new Set(before.filter((_part, n) => !pairs.some(([old]) => old === n)));
  for (let n = pairs.length; n >= 0; n--) {
    const [above, below] = [pairs[n - 1] ?? [-1, -1], pairs[n] ?? [before.length, after.length]];
    const start = before[above[0] + 1]?.at ?? content.size;
    const end = before[below[0]]?.at ?? content.size;
    const nodes = after.slice(above[1] + 1, below[1]).map((part) => moved(part, gone, own));
    if (nodes.length > 0) tr.replaceWith(at + start, at + end, nodes);
    else if (end > start) tr.delete(at + start, at + end);
    const [old, wanted] = [before[above[0]], after[above[1]]];
    if (old && wanted)
      changeTable(tr, { at: at + old.at + 1, content: old.node.content }, wanted.node, own);
  }
}
