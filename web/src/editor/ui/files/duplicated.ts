import type { Node } from "@tiptap/pm/model";
import type { EditorState, Transaction } from "@tiptap/pm/state";

import { changedHere } from "../../schema/origin";
import { idForCopy } from "./origins";
import type { PageRecord } from "./record";

/** A block that has no id yet: it has just been made, and nothing has named it. */
interface Unnamed {
  index: number;
  pos: number;
  node: Node;
}

const idOf = (node: Node): string | null => {
  const id: unknown = node.attrs["id"];
  return typeof id === "string" ? id : null;
};

/** The blocks without an id, those that stand together in one row each. */
function unnamedRows(doc: Node): Unnamed[][] {
  const rows: Unnamed[][] = [];
  doc.forEach((node, pos, index) => {
    if (idOf(node) !== null) return;
    const row = rows.at(-1);
    if (row?.at(-1)?.index === index - 1) row.push({ index, pos, node });
    else rows.push([{ index, pos, node }]);
  });
  return rows;
}

/** Whether `copy` says what `block` says, apart from which block it is and how deep it stands. */
function repeats(copy: Node, block: Node): boolean {
  if (copy.type !== block.type || !copy.content.eq(block.content)) return false;
  return Object.entries(block.attrs).every(
    ([name, value]) => name === "id" || name === "indent" || copy.attrs[name] === value,
  );
}

/** A block that was made as a copy, and the block it is a copy of. */
interface Copied {
  pos: number;
  from: string;
}

/**
 * The blocks that a duplicate has just made. It puts its copies right below the blocks they are
 * copies of, in their order and without ids: a copy stands as many blocks below its original as
 * blocks without an id stand together.
 */
function copiesIn(doc: Node): Copied[] {
  return unnamedRows(doc).flatMap((row) =>
    row.flatMap(({ index, pos, node }) => {
      const original = doc.maybeChild(index - row.length);
      const from = original && repeats(node, original) ? idOf(original) : null;
      return from === null ? [] : [{ pos, from }];
    }),
  );
}

/** What a paste or a drop put on the page says itself where it is from. */
const isBrought = (tr: Transaction): boolean => tr.getMeta("uiEvent") !== undefined;

/**
 * A block that is duplicated while its file is on the way waits for the same file as its copy. The
 * copy is named here, in the change that makes it, so that it is known when it is first drawn: it
 * shows the same progress, and gets the file when it arrives. Only for what this person did just
 * now, and not for a paste, which says by itself which blocks its blocks are copies of.
 */
export function nameDuplicates(
  record: PageRecord,
  transactions: readonly Transaction[],
  state: EditorState,
): Transaction | null {
  if (record.uploads.get().size + record.placed.size === 0) return null;
  if (!changedHere(transactions) || transactions.some(isBrought)) return null;
  const { tr } = state;
  for (const { pos, from } of copiesIn(state.doc)) {
    const id = idForCopy(record, from);
    if (id !== null) tr.setNodeAttribute(pos, "id", id);
  }
  return tr.docChanged ? tr : null;
}
