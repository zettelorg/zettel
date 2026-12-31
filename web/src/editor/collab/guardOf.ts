import { Extension } from "@tiptap/core";
import { type EditorState, Plugin, PluginKey } from "@tiptap/pm/state";

import type { MergeGuard } from "./mergeGuard";

const key = new PluginKey<MergeGuard>("guard");

/** Lets whatever is fetched later ask the guard of a page. */
export const Guarded = Extension.create<{ guard: MergeGuard | null }>({
  name: "guarded",
  // Before whatever asks: a plugin sees only the ones in front of it while the page changes.
  priority: 1000,
  addOptions: () => ({ guard: null }),
  addProseMirrorPlugins() {
    const { guard } = this.options;
    if (!guard) throw new Error("Guarded needs a guard");
    return [new Plugin({ key, state: { init: () => guard, apply: () => guard } })];
  },
});

/** The guard of the page that an editor shows, or `null` without a shared document. */
export const guardOf = (state: EditorState): MergeGuard | null => key.getState(state) ?? null;
