import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";
import type * as Y from "yjs";

import { straightenAnchors } from "./anchors";
import { both } from "./edits";
import type { MergeGuard } from "./mergeGuard";
import { adopt, Edits, type Entry, entryFor, include, ownJoined } from "./undoEntries";
import { without } from "./undone";

/** Undo and the merge guard, each of which has to know what the other one does. */
class Connection {
  private readonly manager: Y.UndoManager;
  private readonly guard: MergeGuard;
  private readonly edits: Edits;
  private readonly own: number;
  /** The entry with which the step that is being made can be reverted. */
  private reverse: Entry | null = null;

  constructor(manager: Y.UndoManager, guard: MergeGuard, edits: Edits) {
    this.manager = manager;
    this.guard = guard;
    this.edits = edits;
    this.own = manager.doc.clientID;
  }

  /** Returns how to stop. */
  start(): () => void {
    const { manager, guard, added, changed } = this;
    manager.on("stack-item-added", added);
    manager.on("stack-item-updated", added);
    // The manager gets it first, and makes the entry with which this step can be reverted.
    manager.doc.on("afterTransaction", changed);
    const stop = guard.onPutBack((putBack) => {
      adopt(manager.undoStack, this.own, putBack, this.edits);
    });
    return () => {
      manager.off("stack-item-added", added);
      manager.off("stack-item-updated", added);
      manager.doc.off("afterTransaction", changed);
      stop();
    };
  }

  private readonly added = ({ stackItem, origin }: { stackItem: Entry; origin: unknown }) => {
    if (origin === this.manager) this.reverse = stackItem;
    else if (this.guard.lastAdded) this.edits.extend(stackItem, this.guard.lastAdded);
  };

  private readonly changed = (transaction: Y.Transaction) => {
    const { manager, own } = this;
    if (transaction.origin === manager) {
      straightenAnchors(transaction);
      this.rescue(transaction);
    }
    // What was joined because of others belongs to whatever it belonged to before.
    const again = [ownJoined(this.guard.takeJoined(), own)];
    for (const stack of [manager.undoStack, manager.redoStack]) {
      adopt(stack, own, again, this.edits);
    }
  };

  /** Puts right what an undo or a redo has just done, and what the next step will do to that. */
  private rescue(transaction: Y.Transaction): void {
    const { manager, guard, edits } = this;
    if (!manager.currStackItem) return;
    const known = edits.get(manager.currStackItem);
    const meant = both(known.added, known.revived);
    const { runs, revived, born } = guard.afterUndo({ meant, transaction });
    const reverse = this.takeReverse(transaction, born.length > 0);
    if (!reverse) return;
    // What the next one restores, which is not what is back already.
    reverse.deletions = without(reverse.deletions, runs);
    include(reverse, guard.takeJoined());
    edits.set(reverse, { ...known, revived });
    adopt([reverse], this.own, born, edits);
  }

  private takeReverse(transaction: Y.Transaction, isNeeded: boolean): Entry | null {
    const { undoing, redoStack, undoStack } = this.manager;
    const { reverse } = this;
    this.reverse = null;
    if (reverse || !isNeeded) return reverse;
    const made = entryFor(transaction);
    (undoing ? redoStack : undoStack).push(made);
    return made;
  }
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
          return { destroy: new Connection(manager, guard, edits).start() };
        },
      }),
    ];
  },
});
