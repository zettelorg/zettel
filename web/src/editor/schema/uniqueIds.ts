import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import { Plugin } from "@tiptap/pm/state";

import { createRandomId, type CreateId } from "./ids";
import { changedHere } from "./origin";

const carriesId = (node: Node): boolean => node.type.spec.attrs?.["id"] !== undefined;

/** Blocks without an id, and later copies of an id that is already taken. */
function findBlocksToName(doc: Node): number[] {
  const seen = new Set<string>();
  const positions: number[] = [];
  doc.forEach((node, pos) => {
    if (!carriesId(node)) return;
    const id: unknown = node.attrs["id"];
    if (typeof id !== "string" || seen.has(id)) positions.push(pos);
    else seen.add(id);
  });
  return positions;
}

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
          for (const pos of findBlocksToName(after.doc)) tr.setNodeAttribute(pos, "id", createId());
          return tr.docChanged ? tr : null;
        },
      }),
    ];
  },
});
