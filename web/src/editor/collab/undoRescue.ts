import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";
import type * as Y from "yjs";

import { straightenAnchors } from "./anchors";
import { both } from "./edits";
import type { MergeGuard } from "./mergeGuard";
import { adopt, Edits, include, ownJoined } from "./undoEntries";
import { without } from "./undone";

/** Puts right what an undo or a redo has just done. In `afterTransaction`, when its reverse is known. */
function rescue(
  { currStackItem, undoing, undoStack, redoStack }: Y.UndoManager,
  { guard, edits, transaction }: { guard: MergeGuard; edits: Edits; transaction: Y.Transaction },
): void {
  if (!currStackItem) return;
  const { edit, revived: before } = edits.get(currStackItem);
  const meant = both(undoing ? edit.added : edit.removed, before);
  const { runs, revived } = guard.afterUndo({ meant, transaction });
  const reverse = (undoing ? redoStack : undoStack).at(-1);
  if (!reverse) return;
  // What the next one restores, which is not what is back already.
  reverse.deletions = without(reverse.deletions, runs);
  include(reverse, guard.takeJoined());
  edits.set(reverse, { edit, revived });
}

/** Tells each of them what the other one does. Returns how to stop that. */
function connect(manager: Y.UndoManager, guard: MergeGuard, edits: Edits): () => void {
  const own = manager.doc.clientID;
  const added = ({ stackItem, origin }: { stackItem: object; origin: unknown }) => {
    if (origin === manager) edits.set(stackItem, edits.get(manager.currStackItem));
    else if (guard.lastEdit) edits.extend(stackItem, guard.lastEdit);
  };
  const changed = (transaction: Y.Transaction) => {
    if (transaction.origin === manager) {
      straightenAnchors(transaction);
      rescue(manager, { guard, edits, transaction });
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
