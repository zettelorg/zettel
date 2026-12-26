import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";

import type { MergeGuard } from "./mergeGuard";
import type { Undone } from "./unrestored";

/** Lets the merge guard look at every undo and redo: they meet what others did meanwhile. */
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
          const rescue = ({ stackItem }: { stackItem: Undone }) => guard.afterUndo(stackItem);
          manager.on("stack-item-popped", rescue);
          return { destroy: () => manager.off("stack-item-popped", rescue) };
        },
      }),
    ];
  },
});
