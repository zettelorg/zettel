import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";
import * as Y from "yjs";

import type { DeleteSet } from "./lostContent";
import { straightenAnchors } from "./anchors";
import { type Edit, noEdit } from "./lineage";
import type { MergeGuard } from "./mergeGuard";
import type { Copy } from "./rescue";
import { without } from "./undone";

/** The edits that an undo can still revert, the oldest first. */
type Stack = { insertions: DeleteSet }[];

interface Popped {
  stackItem: { insertions: DeleteSet; deletions: DeleteSet };
  type: "undo" | "redo";
}

/** What each entry of the two stacks was meant to do. It passes from one stack to the other. */
class Edits {
  private readonly edits = new WeakMap<object, Edit>();

  get(entry: object | null): Edit {
    return (entry && this.edits.get(entry)) ?? noEdit();
  }

  set(entry: object, edit: Edit): void {
    this.edits.set(entry, edit);
  }

  /** Yjs makes one entry of edits that follow each other quickly. */
  extend(entry: object, { typed, discarded, created, removed }: Edit): void {
    const known = this.get(entry);
    this.set(entry, {
      typed: [...known.typed, ...typed],
      discarded: [...known.discarded, ...discarded],
      created: new Set([...known.created, ...created]),
      removed: new Set([...known.removed, ...removed]),
    });
  }
}

/** What of a copy belongs to the edit that made these insertions. */
function ownPart(insertions: DeleteSet, client: number, { original, written }: Copy) {
  const [from, length] = original;
  const [to, size] = written;
  return (insertions.clients.get(client) ?? []).flatMap(({ clock, len }) => {
    const start = Math.max(clock, from);
    const end = Math.min(clock + len, from + length);
    if (start >= end) return [];
    return [
      length === size ? { clock: to + start - from, len: end - start } : { clock: to, len: size },
    ];
  });
}

/**
 * Makes text that was put back part of the edits it first came from. Reverting one of them then takes
 * its text away again, together with whatever else belongs to it, and no other edit does.
 */
function adopt(stack: Stack, client: number, copies: readonly Copy[]): void {
  for (const edit of stack) {
    const parts = copies.flatMap((copy) => ownPart(edit.insertions, client, copy));
    // Yjs cannot read a set with an empty list in it.
    if (parts.length === 0) continue;
    const added = Y.createDeleteSet();
    added.clients.set(client, parts);
    edit.insertions = Y.mergeDeleteSets([edit.insertions, added]);
  }
}

/** Tells each of them what the other one does. Returns how to stop that. */
function connect(manager: Y.UndoManager, guard: MergeGuard, edits: Edits): () => void {
  let last: Y.Transaction | null = null;
  const remember = (transaction: Y.Transaction) => {
    if (transaction.origin !== manager) return;
    straightenAnchors(transaction);
    last = transaction;
  };
  const added = ({ stackItem, origin }: { stackItem: object; origin: unknown }) => {
    if (origin === manager) edits.set(stackItem, edits.get(manager.currStackItem));
    else edits.extend(stackItem, guard.lastEdit);
  };
  const rescue = ({ stackItem, type }: Popped) => {
    if (!last) return;
    const { deletions } = stackItem;
    const step = { type, edit: edits.get(stackItem), deletions, transaction: last };
    const rescued = guard.afterUndo(step);
    // What the next one restores, which is not what is back already.
    const reverse = (type === "undo" ? manager.redoStack : manager.undoStack).at(-1);
    if (reverse) reverse.deletions = without(reverse.deletions, rescued);
  };
  manager.doc.on("afterTransaction", remember);
  manager.on("stack-item-added", added);
  manager.on("stack-item-updated", added);
  manager.on("stack-item-popped", rescue);
  const stop = guard.onPutBack((putBack) => {
    const copies = putBack.flatMap(({ copies: all, block }) => (block ? [...all, block] : all));
    adopt(manager.undoStack, manager.doc.clientID, copies);
  });
  return () => {
    manager.off("stack-item-added", added);
    manager.off("stack-item-updated", added);
    manager.off("stack-item-popped", rescue);
    manager.doc.off("afterTransaction", remember);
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
