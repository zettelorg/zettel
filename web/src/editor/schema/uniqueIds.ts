import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { Plugin, Selection, type Transaction } from "@tiptap/pm/state";

import { createRandomId, type CreateId, readId } from "./ids";
import { changedHere } from "./origin";

const carriesId = (node: Node): boolean => node.type.spec.attrs?.["id"] !== undefined;

/** Blocks next to each other. */
interface Run {
  from: number;
  to: number;
  blocks: Node[];
}

/** Blocks without an id, those whose id is none, and later copies of an id that is already taken. */
function findBlocksToName(doc: Node): Run[] {
  const seen = new Set<string>();
  const runs: Run[] = [];
  doc.forEach((node, from) => {
    if (!carriesId(node)) return;
    const id = readId(node.attrs["id"]);
    if (id !== null && !seen.has(id)) {
      seen.add(id);
      return;
    }
    const to = from + node.nodeSize;
    const last = runs.at(-1);
    if (last?.to === from) {
      last.to = to;
      last.blocks.push(node);
    } else runs.push({ from, to, blocks: [node] });
  });
  return runs;
}

/**
 * One step names the whole run. A step for each block would keep a list of all the blocks of the page
 * for each, which is too much for the browser when somebody pastes a book.
 */
function nameBlocks(tr: Transaction, { from, to, blocks }: Run, createId: CreateId): void {
  const [first, second] = blocks;
  if (first && !second) {
    tr.setNodeAttribute(from, "id", createId());
    return;
  }
  const { selection } = tr;
  const named = blocks.map((node) =>
    node.type.create({ ...node.attrs, id: createId() }, node.content, node.marks),
  );
  tr.replaceWith(from, to, named);
  // Nothing has moved.
  tr.setSelection(Selection.fromJSON(tr.doc, selection.toJSON()));
}

/** Whether it changes nothing that an undo would take back. */
const isNoStep = (tr: Transaction): boolean =>
  !tr.docChanged || tr.getMeta("addToHistory") === false;

/** The same blocks apart from their text: nothing can have lost or duplicated an id. */
function onlyTextChanged(before: Node, after: Node): boolean {
  return (
    before.childCount === after.childCount &&
    after.children.every((next, index) => {
      const old = before.child(index);
      return old === next || old.attrs["id"] === next.attrs["id"];
    })
  );
}

/**
 * Names the blocks this client created. Duplicates made by merges belong to the merge guard, which
 * picks the same one in every client.
 */
export const UniqueIds = Extension.create<{ createId: CreateId }>({
  name: "uniqueIds",
  priority: 900,
  addOptions: () => ({ createId: createRandomId }),
  addProseMirrorPlugins() {
    const { createId } = this.options;
    return [
      new Plugin({
        appendTransaction: (transactions, before, after) => {
          if (!changedHere(transactions) || onlyTextChanged(before.doc, after.doc)) return null;
          const { tr } = after;
          for (const run of findBlocksToName(after.doc)) nameBlocks(tr, run, createId);
          // The names are a part of the change, so they are undone with it, or neither of them is.
          if (transactions.every(isNoStep)) tr.setMeta("addToHistory", false);
          return tr.docChanged ? tr : null;
        },
      }),
    ];
  },
});
