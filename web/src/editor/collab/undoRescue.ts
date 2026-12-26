import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";
import * as Y from "yjs";

import type { DeleteSet } from "./lostContent";
import { straightenAnchors } from "./anchors";
import type { MergeGuard } from "./mergeGuard";
import { without } from "./overreach";
import type { PutBack } from "./rescue";
import type { Undone } from "./unrestored";

/** The edits that an undo can still revert, the oldest first. */
type Stack = { insertions: DeleteSet }[];

interface Popped {
  stackItem: Undone;
  type: "undo" | "redo";
}

/**
 * Makes text that was put back part of the edit it first came from. Reverting that edit then takes the
 * text away again, together with whatever else belongs to it, and no other edit does.
 */
function adopt(stack: Stack, client: number, { origin, inserted }: PutBack): void {
  const edit = stack.findLast(({ insertions }) =>
    Y.isDeleted(insertions, Y.createID(client, origin)),
  );
  if (!edit) return;
  const added = Y.createDeleteSet();
  added.clients.set(
    client,
    inserted.map(([clock, len]) => ({ clock, len })),
  );
  edit.insertions = Y.mergeDeleteSets([edit.insertions, added]);
}

/** Lets undo and the merge guard know of each other: both meet what others did meanwhile. */
export const UndoRescue = Extension.create<{ guard: MergeGuard | null }>({
  name: "undoRescue",
  addOptions: () => ({ guard: null }),
  addProseMirrorPlugins() {
    const { guard } = this.options;
    return [
      new Plugin({
        view: (view) => {
          const manager = yUndoPluginKey.getState(view.state)?.undoManager;
          if (!manager || !guard) throw new Error("UndoRescue needs an undo manager and a guard");
          let last: Y.Transaction | null = null;
          const remember = (transaction: Y.Transaction) => {
            if (transaction.origin !== manager) return;
            straightenAnchors(transaction);
            last = transaction;
          };
          const rescue = ({ stackItem, type }: Popped) => {
            if (!last) return;
            const rescued = guard.afterUndo(stackItem, last);
            // What the next one restores, which is not what is back already.
            const [reverse] = (type === "undo" ? manager.redoStack : manager.undoStack).slice(-1);
            if (reverse) reverse.deletions = without(reverse.deletions, rescued);
          };
          manager.doc.on("afterTransaction", remember);
          manager.on("stack-item-popped", rescue);
          const stop = guard.onPutBack((putBack) => {
            for (const one of putBack) adopt(manager.undoStack, manager.doc.clientID, one);
          });
          return {
            destroy: () => {
              manager.off("stack-item-popped", rescue);
              manager.doc.off("afterTransaction", remember);
              stop();
            },
          };
        },
      }),
    ];
  },
});
