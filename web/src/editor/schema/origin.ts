import { Transaction } from "@tiptap/pm/state";
import { ySyncPluginKey } from "@tiptap/y-tiptap";

/**
 * True when the batch started with a change from Yjs. `appendTransaction` is called again with only
 * the newly appended transactions, so the root has to be looked up through each of them.
 *
 * A plugin must not react to such a change with one of its own: every client would do the same, and
 * the binding does not write the reaction to Yjs before the next local edit.
 */
export function causedByYjs(transactions: readonly Transaction[]): boolean {
  return transactions.some((tr) => {
    const root: unknown = tr.getMeta("appendedTransaction");
    return (root instanceof Transaction ? root : tr).getMeta(ySyncPluginKey) !== undefined;
  });
}

/** True for a batch in which this client changed the document itself. */
export const changedHere = (transactions: readonly Transaction[]): boolean =>
  transactions.some((tr) => tr.docChanged) && !causedByYjs(transactions);

/** True for what somebody else, or a program, has changed, and not for an undo of our own, which comes from Yjs too. */
export function isByOthers(tr: Transaction): boolean {
  const meta: unknown = tr.getMeta(ySyncPluginKey);
  if (typeof meta !== "object" || meta === null) return false;
  return (
    Reflect.get(meta, "isChangeOrigin") === true &&
    Reflect.get(meta, "isUndoRedoOperation") !== true
  );
}
