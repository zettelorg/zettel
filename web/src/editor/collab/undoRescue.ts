import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";
import type * as Y from "yjs";

import { straightenAnchors } from "./anchors";
import { both } from "./edits";
import type { MergeGuard } from "./mergeGuard";
import { adopt, Edits, type Entry, entryFor, include, ownJoined } from "./undoEntries";
import { without } from "./undone";

/** Tells each of them what the other one does. Returns how to stop that. */
function connect(manager: Y.UndoManager, guard: MergeGuard, edits: Edits): () => void {
  const own = manager.doc.clientID;
  /** The entry with which the step that is being made can be reverted. */
  let reverse: Entry | null = null;
  const added = ({ stackItem, origin }: { stackItem: Entry; origin: unknown }) => {
    if (origin === manager) reverse = stackItem;
    else if (guard.lastAdded) edits.extend(stackItem, guard.lastAdded);
  };
  /** Puts right what an undo or a redo has just done. */
  const rescue = (transaction: Y.Transaction) => {
    if (!manager.currStackItem) return;
    const known = edits.get(manager.currStackItem);
    const meant = both(known.added, known.revived);
    const { runs, revived, born } = guard.afterUndo({ meant, transaction });
    if (!reverse && born.length > 0) {
      const made = entryFor(transaction);
      (manager.undoing ? manager.redoStack : manager.undoStack).push(made);
      reverse = made;
    }
    if (!reverse) return;
    // What the next one restores, which is not what is back already.
    reverse.deletions = without(reverse.deletions, runs);
    include(reverse, guard.takeJoined());
    edits.set(reverse, { ...known, revived });
    adopt([reverse], own, born, edits);
    reverse = null;
  };
  const changed = (transaction: Y.Transaction) => {
    if (transaction.origin === manager) {
      straightenAnchors(transaction);
      rescue(transaction);
    }
    // What was joined because of others belongs to whatever it belonged to before.
    const again = [ownJoined(guard.takeJoined(), own)];
    for (const stack of [manager.undoStack, manager.redoStack]) adopt(stack, own, again, edits);
  };
  manager.on("stack-item-added", added);
  manager.on("stack-item-updated", added);
  // The manager gets it first, and makes the entry with which this step can be reverted.
  manager.doc.on("afterTransaction", changed);
  const stop = guard.onPutBack((putBack) => adopt(manager.undoStack, own, putBack, edits));
  return () => {
    manager.off("stack-item-added", added);
    manager.off("stack-item-updated", added);
    manager.doc.off("afterTransaction", changed);
    stop();
  };
}

/** Lets undo and the merge guard know of each other: both meet what others did meanwhile. */
export const UndoRescue = Extension.create<{ guard: MergeGuard | null }>({
  name: "undoRescue",
  addOptions: () => ({ guard: null }),
  addProseMirrorPlugins() {
    const { guard } = this.options;
    const edits = new Edits();
    return [
      new Plugin({
        view: (view) => {
          const manager = yUndoPluginKey.getState(view.state)?.undoManager;
          if (!manager || !guard) throw new Error("UndoRescue needs an undo manager and a guard");
          return { destroy: connect(manager, guard, edits) };
        },
      }),
    ];
  },
});
