// A ProseMirror schema with every shape the engine has to carry: numbers, booleans and lists in
// attributes, text next to inline nodes, nested elements, and a mark that overlaps itself.
import { Schema } from "prosemirror-model";

/** Attributes that all default to null, but for those given a value. */
const attrs = (defaults) =>
  Object.fromEntries(Object.entries(defaults).map(([name, value]) => [name, { default: value }]));

const block = { id: null, indent: 0 };
const cell = { content: "inline*", attrs: attrs({ colspan: 1, rowspan: 1, colwidth: null }) };

export const schema = new Schema({
  nodes: {
    doc: { content: "block*" },
    textBlock: {
      group: "block",
      content: "inline*",
      attrs: attrs({ ...block, kind: "paragraph", level: null, checked: null, color: null }),
    },
    codeBlock: {
      group: "block",
      content: "text*",
      marks: "",
      code: true,
      attrs: attrs({ ...block, language: null }),
    },
    divider: { group: "block", attrs: attrs(block) },
    image: { group: "block", attrs: attrs({ ...block, fileId: null, width: null }) },
    table: { group: "block", content: "tableRow*", attrs: attrs(block) },
    tableRow: { content: "(tableCell | tableHeader)*" },
    tableCell: cell,
    tableHeader: cell,
    text: { group: "inline" },
    hardBreak: { group: "inline", inline: true },
    mention: { group: "inline", inline: true, attrs: attrs({ id: null, userId: null }) },
  },
  marks: {
    link: { attrs: { href: {} }, inclusive: false },
    bold: {},
    italic: {},
    code: {},
    color: { attrs: attrs({ text: null, background: null }) },
    comment: { attrs: { threadId: {} }, excludes: "", inclusive: false },
  },
});

/** The elements that always hold a text, even an empty one. */
export const TEXT_HOLDERS = new Set(["textBlock", "codeBlock", "tableCell", "tableHeader"]);
