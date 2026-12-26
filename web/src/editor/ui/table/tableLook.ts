import "./table.css";

import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { Plugin, PluginKey, type Transaction } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

import { readIndent } from "../../schema/attributes";
import { causedByYjs } from "../../schema/origin";
import { sameOutline } from "../../flat/outlinePlugin";

/**
 * The element of a table is the table library's own, which knows nothing of blocks. What a block is
 * drawn with is given to it from here: the class of a block, and the depth it is stored with.
 */
function build(doc: Node): DecorationSet {
  const decorations: Decoration[] = [];
  doc.forEach((node, pos) => {
    if (node.type.name !== "table") return;
    const look = {
      class: "blk blk-table",
      "data-block": "table",
      style: `--own-indent: ${readIndent(node.attrs["indent"])}`,
    };
    decorations.push(Decoration.node(pos, pos + node.nodeSize, look));
  });
  return decorations.length === 0 ? DecorationSet.empty : DecorationSet.create(doc, decorations);
}

function apply(tr: Transaction, value: DecorationSet): DecorationSet {
  if (!tr.docChanged) return value;
  const isKept = !causedByYjs([tr]) && sameOutline(tr.before, tr.doc);
  return isKept ? value.map(tr.mapping, tr.doc) : build(tr.doc);
}

const key = new PluginKey<DecorationSet>("tableLook");

export const TableLook = Extension.create({
  name: "tableLook",
  addProseMirrorPlugins: () => [
    new Plugin<DecorationSet>({
      key,
      state: { init: (_, { doc }) => build(doc), apply },
      props: { decorations: (state) => key.getState(state) },
    }),
  ],
});
