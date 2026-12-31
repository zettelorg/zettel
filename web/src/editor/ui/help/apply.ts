import { Fragment, type Node, Slice } from "@tiptap/pm/model";
import type { EditorState, Transaction } from "@tiptap/pm/state";

import { isTextBlock, readBlocks } from "../../flat/model";
import { asCopy } from "../../schema/copy";
import type { Range } from "../kept";
import { belowFamily } from "../steps";
import { compare, marksToChange, piecesOf } from "./pieces";

/**
 * Puts a suggestion on the page. **A word that stays is the same letters**: with its comment, its
 * colour and the mention that it is, and for whoever types beside it meanwhile. So lines are changed
 * word by word, and a block that is still the same one is never written anew.
 */

/** Changes the line at `from` into `now`, from its end on, so that no place before it moves. */
function changeLine(tr: Transaction, from: number, old: Fragment, now: Fragment): void {
  const [before, after] = [piecesOf(old), piecesOf(now)];
  const { kept, changes } = compare(before, after);
  for (const [a, b] of kept) {
    const [piece, wanted] = [before[a], after[b]];
    if (!piece || !wanted) continue;
    const { gone, more } = marksToChange(piece.node.marks, wanted.node.marks);
    const [start, end] = [from + piece.at, from + piece.at + piece.size];
    for (const mark of gone) tr.removeMark(start, end, mark);
    for (const mark of more) tr.addMark(start, end, mark);
  }
  for (const { from: first, to, pieces } of changes.toReversed()) {
    const start = from + (before[first]?.at ?? old.size);
    const end = to === first ? start : from + (before[to]?.at ?? old.size);
    tr.replaceWith(
      start,
      end,
      pieces.map(({ node }) => node),
    );
  }
}

/** Whether two nodes differ in nothing but what is in them. The id and the indent are the page's. */
function isSameKind(old: Node, now: Node): boolean {
  if (old.type !== now.type) return false;
  return Object.entries(now.attrs).every(
    ([name, value]) => SILENT.has(name) || value === null || value === old.attrs[name],
  );
}

/** What a suggestion does not know of a block, or gives back only as Markdown has it. */
const SILENT = new Set([
  "id",
  "indent",
  "icon",
  "color",
  "colwidth",
  "width",
  "align",
  "naturalWidth",
  "naturalHeight",
  "level",
  "checked",
]);

/** Changes what is in a node into what is in another one. `at` is where its content begins. */
function changeInside(tr: Transaction, at: number, old: Fragment, now: Node): void {
  if (now.inlineContent) {
    changeLine(tr, at, old, now.content);
    return;
  }
  // A table of the same shape is changed cell by cell. Any other is another table.
  const isSameShape =
    old.childCount === now.childCount &&
    old.content.every((child, n) => isSameKind(child, now.child(n)));
  if (!isSameShape) {
    tr.replaceWith(at, at + old.size, now.content);
    return;
  }
  const places: number[] = [];
  old.forEach((_child, offset) => places.push(at + offset + 1));
  for (let n = old.childCount - 1; n >= 0; n--)
    changeInside(tr, places[n] ?? at, old.child(n).content, now.child(n));
}

/** A block of the page as far as it is marked: all of it, or the end or the beginning of its line. */
interface Part {
  node: Node;
  pos: number;
  content: Fragment;
  /** Where the marked part of its content begins. */
  at: number;
  isWhole: boolean;
}

function partsOf(doc: Node, { from, to }: Range): Part[] {
  return readBlocks(doc)
    .filter(({ pos, end }) => end > from && pos < to)
    .map(({ node, pos, end }) => {
      const [start, stop] = [Math.max(from, pos + 1), Math.min(to, end - 1)];
      const isWhole = node.isAtom || (start <= pos + 1 && stop >= end - 1);
      const content = isWhole ? node.content : node.content.cut(start - pos - 1, stop - pos - 1);
      return { node, pos, content, at: isWhole ? pos + 1 : start, isWhole };
    });
}

/** For each new block, the block of the page that it was, in their order: one behind the other. */
function matched(parts: readonly Part[], nodes: readonly Node[]): (Part | null)[] {
  let next = 0;
  return nodes.map((node) => {
    const id: unknown = node.attrs["id"];
    const found =
      id === null ? -1 : parts.findIndex((part, n) => n >= next && part.node.attrs["id"] === id);
    if (found === -1) return null;
    next = found + 1;
    return parts[found] ?? null;
  });
}

/** Takes away what was marked of a block. */
function takeAway(tr: Transaction, { pos, node, at, content, isWhole }: Part): void {
  if (isWhole) tr.delete(pos, pos + node.nodeSize);
  else tr.delete(at, at + content.size);
}

/** Where new blocks go that stand behind all others. The end of a line that was not marked is behind them, too. */
function behindAll(parts: readonly Part[], range: Range): number {
  const last = parts.at(-1);
  if (last === undefined) return range.to;
  const isTail = parts.length > 1 && !last.isWhole;
  return isTail ? last.pos : last.pos + last.node.nodeSize;
}

/** Takes away the blocks behind `pos`, from the last one on. */
function takeAwayBehind(tr: Transaction, left: Set<Part>, pos: number): void {
  for (const part of [...left].toReversed()) {
    if (part.pos <= pos) return;
    takeAway(tr, part);
    left.delete(part);
  }
}

function changeBlocks(tr: Transaction, range: Range, nodes: readonly Node[]): void {
  const parts = partsOf(tr.doc, range);
  const origins = matched(parts, nodes);
  const [first] = parts;
  // Where a new block goes: in front of the one that it stands before now.
  let before = behindAll(parts, range);
  const left = new Set(parts);
  for (let n = nodes.length - 1; n >= 0; n--) {
    const [node, part] = [nodes[n], origins[n]];
    if (!node) continue;
    if (!part) {
      // Nothing goes in front of a line of which only the end was marked: its beginning stays where it is.
      const isAbove = before === first?.pos && !first.isWhole;
      tr.insert(isAbove ? first.pos + first.node.nodeSize : before, node);
      continue;
    }
    // Whatever stands between this one and the one behind it is gone. All of that is behind it.
    takeAwayBehind(tr, left, part.pos);
    left.delete(part);
    changeOne(tr, part, node);
    before = part.pos;
  }
  takeAwayBehind(tr, left, -1);
}

/** One block that is still the same one. */
function changeOne(tr: Transaction, part: Part, node: Node): void {
  const { pos, node: old, at, content, isWhole } = part;
  if (old.type !== node.type) {
    if (isWhole) tr.replaceWith(pos, pos + old.nodeSize, node);
    return;
  }
  if (!old.isAtom) changeInside(tr, at, content, node);
  if (isWhole && isTextBlock(old) && old.attrs["kind"] !== node.attrs["kind"]) {
    const known = Object.entries(node.attrs).filter(([name]) =>
      ["kind", "level", "start"].includes(name),
    );
    tr.setNodeMarkup(pos, null, { ...old.attrs, ...Object.fromEntries(known) });
  }
}

/** All lines of the nodes as one, with a line break between two: a cell of a table has no more than that. */
function asOneLine(nodes: readonly Node[], doc: Node): Fragment {
  const { schema } = doc.type;
  const lines: Fragment[] = [];
  for (const node of nodes) {
    if (node.inlineContent) lines.push(node.content);
    else
      node.descendants((inner) => {
        if (inner.inlineContent) lines.push(inner.content);
        return !inner.inlineContent;
      });
  }
  const said = lines.filter((line) => line.size > 0);
  return said.reduce(
    (all, line) =>
      all.size === 0 ? line : all.append(Fragment.from(schema.node("hardBreak"))).append(line),
    Fragment.empty,
  );
}

/**
 * Puts `nodes` in the place of the marked text. `null` when they are nothing, which is no suggestion: whoever wants
 * the text gone deletes it.
 */
export function replaceMarked(
  state: EditorState,
  range: Range,
  nodes: readonly Node[],
): Transaction | null {
  const { tr, doc } = state;
  const [$from, $to] = [doc.resolve(range.from), doc.resolve(range.to)];
  if (nodes.length === 0) return null;
  if (!$from.sameParent($to)) {
    changeBlocks(tr, range, nodes);
    return tr;
  }
  const old = $from.parent.content.cut($from.parentOffset, $to.parentOffset);
  const [only] = nodes;
  if ($from.depth > 1 || (nodes.length === 1 && only?.inlineContent === true)) {
    const isLine = nodes.length === 1 && only?.inlineContent === true;
    changeLine(tr, range.from, old, isLine ? only.content : asOneLine(nodes, doc));
    return tr;
  }
  // One line became several. The words around the marked ones stay before the first and behind the last.
  const isOpen = (node: Node | undefined) => (node !== undefined && isTextBlock(node) ? 1 : 0);
  const [open, close] = [isOpen(only), isOpen(nodes.at(-1))];
  tr.replace(range.from, range.to, new Slice(Fragment.fromArray([...nodes]), open, close));
  return tr;
}

/** Puts copies of `nodes` below the last block of the range, and of what is under that. */
export function insertBelow(
  state: EditorState,
  pos: number,
  nodes: readonly Node[],
): Transaction | null {
  if (nodes.length === 0) return null;
  const blocks = readBlocks(state.doc);
  const block = blocks.find(({ end }) => end >= pos) ?? blocks.at(-1);
  const at = block ? belowFamily(blocks, block) : state.doc.content.size;
  return state.tr.insert(
    at,
    asCopy(Fragment.fromArray(nodes.map((node) => under(node, block?.indent ?? 0)))),
  );
}

const under = (node: Node, indent: number): Node =>
  node.type.create(
    { ...node.attrs, id: null, indent: Number(node.attrs["indent"]) + indent },
    node.content,
    node.marks,
  );

/** Words that go on behind others: with a space between them, unless one of the two has it or begins with a sign. */
function goingOn(before: Node, said: Fragment): Fragment {
  const [last, first] = [before.lastChild?.text, said.firstChild?.text ?? ""];
  const isApart =
    before.childCount === 0 || /\s$/u.test(last ?? "") || /^[\s.,;:!?…)\]]/u.test(first);
  return isApart ? said : Fragment.from(before.type.schema.text(" ")).append(said);
}

const isParagraph = (node: Node): boolean =>
  isTextBlock(node) && node.attrs["kind"] === "paragraph";

/**
 * Goes on behind the text of a block: a first paragraph goes on in its line, and the others stand below it. An empty line
 * is where it begins.
 */
export function goOn(state: EditorState, pos: number, nodes: readonly Node[]): Transaction | null {
  const block = readBlocks(state.doc).find((one) => one.pos === pos);
  const [first, ...rest] = nodes;
  if (!block || first === undefined) return null;
  const { node, end, indent } = block;
  if (!isTextBlock(node)) return insertBelow(state, end, nodes);
  if (!isParagraph(first)) {
    if (node.content.size > 0) return insertBelow(state, end, nodes);
    return state.tr.replaceWith(
      pos,
      end,
      nodes.map((one) => under(one, indent)),
    );
  }
  // What stands below comes first: it moves nothing that is above it.
  const tr = insertBelow(state, end, rest) ?? state.tr;
  return tr.insert(end - 1, asCopy(goingOn(node, first.content)));
}
