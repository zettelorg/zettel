import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";
import type * as Y from "yjs";

import { straightenAnchors } from "./anchors";
import type { MergeGuard } from "./mergeGuard";
import { adopt, Meanings, type Entry, entryFor, include, ownJoined } from "./undoEntries";
import { type Reverted, without } from "./undone";

/** Undo and the merge guard, each of which has to know what the other one does. */
class Connection {
  private readonly manager: Y.UndoManager;
  private readonly guard: MergeGuard;
  private readonly meanings: Meanings;
  private readonly own: number;
  /** The entry with which the step that is being made can be reverted. */
  private reverse: Entry | null = null;

  constructor(manager: Y.UndoManager, guard: MergeGuard, meanings: Meanings) {
    this.manager = manager;
    this.guard = guard;
    this.meanings = meanings;
    this.own = manager.doc.clientID;
  }

  /** Returns how to stop. */
  start(): () => void {
    const { manager, guard, added, changed } = this;
    manager.on("stack-item-added", added);
    manager.on("stack-item-updated", added);
    // The manager gets it first, and makes the entry with which this step can be reverted.
    manager.doc.on("afterTransaction", changed);
    const stops = [
      guard.watchUndo(this.reverted),
      guard.onPutBack((putBack) => adopt(manager.undoStack, this.own, putBack, this.meanings)),
    ];
    return () => {
      manager.off("stack-item-added", added);
      manager.off("stack-item-updated", added);
      manager.doc.off("afterTransaction", changed);
      for (const stop of stops) stop();
    };
  }

  private readonly added = ({ stackItem, origin }: { stackItem: Entry; origin: unknown }) => {
    if (origin === this.manager) this.reverse = stackItem;
    else if (this.guard.lastEdit) this.meanings.extend(stackItem, this.guard.lastEdit);
  };

  /**
   * An undo takes away what the edit had added, and brings back what it had removed. A redo does the
   * opposite, but whoever had deleted one of two copies did not mean the text to go.
   */
  private readonly reverted = ({ origin }: Y.Transaction): Reverted | null => {
    const { currStackItem, undoing } = this.manager;
    if (origin !== this.manager || !currStackItem) return null;
    const { added, removed, discarded } = this.meanings.get(currStackItem);
    if (undoing) return { takes: added, brings: removed };
    return { takes: { text: discarded, blocks: removed.blocks }, brings: added };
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
      adopt(stack, own, again, this.meanings);
    }
  };

  /** Tells the entry that reverts an undo or a redo what the guard has put right since. */
  private rescue(transaction: Y.Transaction): void {
    const { manager, guard, meanings } = this;
    const { lastUndo } = guard;
    if (!manager.currStackItem || !lastUndo) return;
    const { runs, born } = lastUndo;
    const reverse = this.takeReverse(transaction, born.length > 0);
    if (!reverse) return;
    // What the next one restores, which is not what is back already.
    reverse.deletions = without(reverse.deletions, runs);
    include(reverse, guard.takeJoined());
    meanings.set(reverse, meanings.get(manager.currStackItem));
    adopt([reverse], this.own, born, meanings, manager.undoing ? "removed" : "added");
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
    const meanings = new Meanings();
    return [
      new Plugin({
        view: (view) => {
          const manager = yUndoPluginKey.getState(view.state)?.undoManager;
          if (!manager || !guard) throw new Error("UndoRescue needs an undo manager and a guard");
          return { destroy: new Connection(manager, guard, meanings).start() };
        },
      }),
    ];
  },
});
