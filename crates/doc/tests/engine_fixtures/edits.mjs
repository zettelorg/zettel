// Random edits, the same ones for the same seed.
import { schema } from "./schema.mjs";

export function random(seed) {
  let state = seed;
  const next = () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32;
  };
  const below = (count) => Math.floor(next() * count);
  return { below, pick: (list) => list[below(list.length)], chance: (p) => next() < p };
}

const LETTERS = ["a", "b", "ø", "字", "🔥", "👩‍👩‍👧", " "];
const KINDS = ["paragraph", "heading", "bulleted", "todo", "quote"];

const word = (r) => Array.from({ length: 1 + r.below(6) }, () => r.pick(LETTERS)).join("");

function mark(r) {
  const name = r.pick(Object.keys(schema.marks));
  const attributes = {
    link: () => ({ href: `https://example.org/${r.below(3)}` }),
    color: () => ({ text: r.pick(["red", null]), background: r.pick(["#fff", null]) }),
    comment: () => ({ threadId: `thread-${r.below(4)}` }),
  };
  return schema.mark(name, attributes[name]?.());
}

const id = (r) => `b${r.below(1e9).toString(36)}`;

function inline(r) {
  const content = [schema.text(word(r), r.chance(0.4) ? [mark(r)] : [])];
  if (r.chance(0.2)) content.push(schema.node("mention", { id: id(r), userId: "u1" }));
  if (r.chance(0.2)) content.push(schema.node("hardBreak"), schema.text(word(r)));
  return content;
}

function table(r) {
  const row = (type) => {
    const attributes = { colwidth: r.chance(0.5) ? [120 + r.below(9)] : null };
    return schema.node("tableRow", null, [
      schema.node(type, attributes, inline(r)),
      schema.node(type),
    ]);
  };
  return schema.node("table", { id: id(r) }, [row("tableHeader"), row("tableCell")]);
}

const BLOCKS = [
  (r) => schema.node("textBlock", { id: id(r), indent: r.below(4) }, inline(r)),
  (r) => schema.node("textBlock", { id: id(r), kind: "todo", checked: r.chance(0.5) }, inline(r)),
  (r) => schema.node("textBlock", { id: id(r), kind: "heading", level: 1 + r.below(3) }),
  (r) => schema.node("codeBlock", { id: id(r), language: "rust" }, schema.text(word(r))),
  (r) => schema.node("divider", { id: id(r) }),
  (r) =>
    schema.node("image", { id: id(r), fileId: "f1", width: r.pick([320, 62.5, 0.1, 2 ** 31]) }),
  table,
];

export const block = (r) => r.pick(BLOCKS)(r);

/** Every kind of block once. */
export const everyBlock = (r) => BLOCKS.map((make) => make(r));

/** The start and the end of the content of a random node with inline content. */
function textRange(r, doc) {
  const ranges = [];
  doc.descendants((node, at) => {
    if (node.inlineContent) ranges.push([at + 1, at + 1 + node.content.size]);
  });
  return ranges.length > 0 ? r.pick(ranges) : null;
}

/** A position in a range of text that is not inside a character. */
function position(r, doc, [start, end]) {
  const at = start + r.below(end - start + 1);
  const before = doc.textBetween(Math.max(start, at - 1), at);
  return /[\ud800-\udbff]$/.test(before) ? at - 1 : at;
}

function blockAt(r, doc) {
  const index = r.below(doc.childCount);
  let at = 0;
  for (let i = 0; i < index; i++) at += doc.child(i).nodeSize;
  return { at, node: doc.child(index) };
}

/** Changes made to text. `part` is a random range in one block. */
const TEXT_EDITS = [
  (r, tr, [from]) => tr.insert(from, schema.text(word(r))),
  (r, tr, [from]) => tr.insert(from, schema.text(word(r))),
  (r, tr, [from, to]) => tr.delete(from, to),
  (r, tr, [from, to]) => tr.addMark(from, to, mark(r)),
  (r, tr, [from, to]) => tr.addMark(from, to, mark(r)),
  (r, tr, [from, to]) => tr.removeMark(from, to, r.pick(Object.values(schema.marks))),
];

const BLOCK_EDITS = [
  (r, tr, { at }) => tr.insert(at, block(r)),
  (r, tr, { at, node }) => tr.delete(at, at + node.nodeSize),
  (r, tr, { at }) => tr.setNodeAttribute(at, "indent", r.below(8)),
  (r, tr, { at, node }) => {
    if (node.type.name === "textBlock") tr.setNodeAttribute(at, "kind", r.pick(KINDS));
  },
];

export function randomEdit(r, tr) {
  const { doc } = tr;
  if (doc.childCount < 2) return tr.insert(doc.content.size, block(r));
  const range = r.chance(0.75) && textRange(r, doc);
  if (!range) return r.pick(BLOCK_EDITS)(r, tr, blockAt(r, doc));
  const ends = [position(r, doc, range), position(r, doc, range)].sort((a, b) => a - b);
  return r.pick(TEXT_EDITS)(r, tr, ends);
}
