import { Fragment, type Mark, type Node } from "@tiptap/pm/model";
import type { EditorState, Transaction } from "@tiptap/pm/state";

import { idOf, isTextBlock } from "../../flat/model";
import { MAX_INDENT } from "../../schema/attributes";
import { displayKind, displayLevel } from "../../schema/kinds";
import { createRandomId } from "../../schema/ids";
import type { Range } from "../kept";
import { blockOf } from "./fromPage";
import { changeLine, changeTable } from "./line";
import { endOf, isInCell, type Part, partsIn } from "./marked";
import { piecesOf, sharedOwn, withMarks } from "./pieces";
import { type Gap, planOf, type Staying } from "./plan";

/**
 * Puts a suggestion in the place of marked text. What the page is to be is decided first (`plan.ts`), and then it is
 * changed from the end to the beginning: so every place is still where it was when its turn comes.
 */

/** What everything in these stretches has of the page. */
const sharedIn = (stretches: readonly Fragment[]): Mark[] =>
  sharedOwn(stretches.flatMap((stretch) => piecesOf(stretch)));

/** The lines in a block: its own, or those of the cells of a table. */
function linesIn(node: Node): Fragment[] {
  if (node.inlineContent) return [node.content];
  const lines: Fragment[] = [];
  node.descendants((inner) => {
    if (inner.inlineContent) lines.push(inner.content);
    return !inner.inlineContent;
  });
  return lines;
}

/** All lines of the nodes as one, with a line break between two: a cell of a table has no more than that. */
function asOneLine(nodes: readonly Node[], doc: Node): Fragment {
  const lines = nodes.flatMap(linesIn).filter((line) => line.size > 0);
  const lineBreak = Fragment.from(doc.type.schema.node("hardBreak"));
  return lines.reduce(
    (all, line) => (all.size === 0 ? line : all.append(lineBreak).append(line)),
    Fragment.empty,
  );
}

/** The same node with these words, and with what the words that it takes the place of shared. */
function withOwn(node: Node, own: readonly Mark[]): Node {
  if (node.isInline) return withMarks(node, own);
  if (node.isLeaf || node.type.spec.marks === "") return node;
  return node.copy(Fragment.fromArray(node.children.map((child) => withOwn(child, own))));
}

const newBlock = (node: Node, indent: number, own: readonly Mark[]): Node =>
  node.type.create(
    { ...node.attrs, id: null, indent: Math.min(indent, MAX_INDENT) },
    withOwn(node, own).content,
  );

function fillGap(tr: Transaction, { from, to, gone, nodes }: Gap, own: readonly Mark[]): void {
  if (nodes.length === 0) {
    if (to > from) tr.delete(from, to);
    return;
  }
  const lost = gone.length === 0 ? own : [...own, ...sharedIn(gone.flatMap(linesIn))];
  tr.replaceWith(
    from,
    to,
    nodes.map(({ node, indent }) => newBlock(node, indent, lost)),
  );
}

/** What a kind of text has besides, which another kind before it does not. */
const OF_KIND = ["kind", "level", "start", "checked", "icon", "color"];

/** What of a line of text becomes another one: its kind, and the level or the tick that the suggestion says. */
function textAttrs(old: Node, now: Node): Record<string, unknown> {
  const { attrs } = now;
  if (displayKind(old.attrs["kind"]) !== attrs["kind"])
    return Object.fromEntries(OF_KIND.map((name) => [name, attrs[name] ?? null]));
  const isTicked = old.attrs["checked"] === true;
  return {
    ...(attrs["kind"] === "heading" &&
      displayLevel(old.attrs["level"]) !== attrs["level"] && { level: attrs["level"] }),
    ...(attrs["kind"] === "todo" &&
      isTicked !== (attrs["checked"] === true) && { checked: attrs["checked"] }),
  };
}

/** What a suggestion says of a block without a line: which file, which name. What it leaves out stays. */
const SAID = ["fileId", "pageId", "alt", "name", "language", "view", "height"];

const leafAttrs = (old: Node, now: Node): Record<string, unknown> =>
  Object.fromEntries(
    SAID.filter(
      (name) => (now.attrs[name] ?? "") !== "" && now.attrs[name] !== old.attrs[name],
    ).map((name) => [name, now.attrs[name]]),
  );

/** One block that stays: its marked part becomes what the suggestion has for it, and nothing else of it changes. */
function changeBlock(tr: Transaction, { part, node, indent }: Staying, own: readonly Mark[]): void {
  const { node: old, pos, from, to } = part;
  const at = pos + 1 + from;
  if (node === null) {
    if (old.inlineContent && to > from) tr.delete(at, pos + 1 + to);
    return;
  }
  if (old.type !== node.type) {
    const other = newBlock(node, indent, own);
    tr.replaceWith(
      pos,
      pos + old.nodeSize,
      other.type.create({ ...other.attrs, id: idOf(old) }, other.content),
    );
    return;
  }
  const content = old.content.cut(from, to);
  if (old.inlineContent) changeLine(tr, { at, content }, node.content, own);
  else if (!old.isLeaf) changeTable(tr, { at, content }, node, own);
  const attrs = {
    ...(isTextBlock(old) ? textAttrs(old, node) : leafAttrs(old, node)),
    ...(indent !== part.indent && { indent: Math.min(indent, MAX_INDENT) }),
  };
  if (Object.keys(attrs).length > 0) tr.setNodeMarkup(pos, null, { ...old.attrs, ...attrs });
}

/** A mention in the suggestion that is none of the page yet is a new one, and tells its person. */
function named(node: Node): Node {
  if (node.type.name === "mention" && idOf(node) === null)
    return node.type.create({ ...node.attrs, id: createRandomId() }, null, node.marks);
  if (node.isLeaf) return node;
  return node.copy(Fragment.fromArray(node.children.map(named)));
}

/** Of two mentions with one id in what was changed, or in that and beside it, one gets another. */
function nameTwins(tr: Transaction, from: number, to: number): void {
  const found: { pos: number; node: Node; isInside: boolean }[] = [];
  tr.doc.descendants((node, pos) => {
    if (node.type.name === "mention" && idOf(node) !== null)
      found.push({ pos, node, isInside: pos >= from && pos < to });
  });
  const taken = new Set(found.filter(({ isInside }) => !isInside).map(({ node }) => idOf(node)));
  for (const { pos, node } of found.filter(({ isInside }) => isInside)) {
    const id = idOf(node);
    if (taken.has(id)) tr.setNodeMarkup(pos, null, { ...node.attrs, id: createRandomId() });
    taken.add(id);
  }
}

/** A line in the middle of which other blocks come is two: what stands behind the marked words goes on by itself. */
function split(tr: Transaction, { node, pos, to }: Part): Part[] {
  const attrs = { ...node.attrs, id: null };
  tr.split(pos + 1 + to, 1, [{ type: node.type, attrs }]);
  const [above, below] = [tr.doc.nodeAt(pos), tr.doc.nodeAt(pos + to + 2)];
  if (!above || !below) return [];
  return [
    { node: above, pos },
    { node: below, pos: pos + to + 2 },
  ].map((half) => ({
    ...half,
    indent: 0,
    from: 0,
    to: 0,
  }));
}

/** The part of one line that is marked, if the suggestion is one line too: then it is that, whatever kind of line it is. */
function pieceOfLine(parts: readonly Part[], nodes: readonly Node[]): Part | null {
  const [[part], [node]] = [parts, nodes];
  if (!part || !node || parts.length > 1 || nodes.length > 1) return null;
  const isWhole = part.from === 0 && part.to === part.node.content.size;
  return !isWhole && node.inlineContent && node.type === part.node.type ? part : null;
}

/** The marked blocks, of which none but the last has text behind what is marked of it. */
function partsToChange(tr: Transaction, parts: readonly Part[]): readonly Part[] {
  const [part, other] = parts;
  if (!part || other || part.to === part.node.content.size) return parts;
  const { indent, from, to } = part;
  const [above, below] = split(tr, part);
  return above && below
    ? [
        { ...above, indent, from, to },
        { ...below, indent },
      ]
    : parts;
}

function changeBlocks(tr: Transaction, range: Range, nodes: readonly Node[], own: Mark[]): void {
  const marked = partsIn(tr.doc, range);
  const piece = pieceOfLine(marked, nodes);
  const [only] = nodes;
  if (piece && only) {
    const content = piece.node.content.cut(piece.from, piece.to);
    changeLine(tr, { at: range.from, content }, only.content, own);
    return;
  }
  const isUnknown = (node: Node) => blockOf(node).length === 0;
  const { staying, gaps } = planOf({ parts: partsToChange(tr, marked), nodes, isUnknown });
  for (let n = gaps.length - 1; n >= 0; n--) {
    const [gap, block] = [gaps[n], staying[n - 1]];
    if (gap) fillGap(tr, gap, own);
    if (block) changeBlock(tr, block, own);
  }
}

/** The end of a table that is changed as a whole although the range ends inside of it. */
function tableEnd(doc: Node, range: Range): number {
  const last = isInCell(doc, range) ? undefined : partsIn(doc, range).at(-1);
  return last && !last.node.inlineContent ? endOf(last) : 0;
}

/**
 * Puts `nodes` in the place of the marked text. `null` when they are nothing, which is no suggestion: whoever wants
 * the text gone deletes it.
 */
export function replaceMarked(
  state: EditorState,
  range: Range,
  suggested: readonly Node[],
): Transaction | null {
  const { tr, doc } = state;
  if (suggested.length === 0) return null;
  const nodes = suggested.map(named);
  if (isInCell(doc, range)) {
    const $from = doc.resolve(range.from);
    const content = $from.parent.content.cut(
      $from.parentOffset,
      doc.resolve(range.to).parentOffset,
    );
    changeLine(tr, { at: range.from, content }, asOneLine(nodes, doc), sharedIn([content]));
  } else {
    const marked = partsIn(doc, range).map(({ node, from, to }) =>
      node.inlineContent ? node.cut(from, to) : node,
    );
    changeBlocks(tr, range, nodes, sharedIn(marked.flatMap(linesIn)));
  }
  const behind = doc.content.size - Math.max(range.to, tableEnd(doc, range));
  nameTwins(tr, range.from, tr.doc.content.size - behind);
  return tr;
}
