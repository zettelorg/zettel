import { Extension } from "@tiptap/core";
import { Plugin, PluginKey } from "@tiptap/pm/state";

const key = new PluginKey<number>("viewStays");

/**
 * **The view moves only for a change that asks for it** (`tr.scrollIntoView()`), which is one that somebody types,
 * or a key that leads somewhere.
 *
 * ProseMirror moves it for one thing more. A text that gets the focus from a press on something that is no text, as a
 * picture is, has the browser put its caret at the start of the text. ProseMirror puts that back where the caret was
 * before, and then scrolls to it: nobody has pressed there. On a page that was only read until then the caret
 * is at the top.
 */
export const ViewStays = Extension.create({
  name: "viewStays",
  // Before whoever else has a say in this.
  priority: 2000,
  addProseMirrorPlugins() {
    let isAsked = false;
    return [
      new Plugin<number>({
        key,
        // How often it was asked for.
        state: { init: () => 0, apply: (tr, count) => (tr.scrolledIntoView ? count + 1 : count) },
        view: () => ({
          // Right before the view is moved, in the same turn.
          update: ({ state }, before) => {
            if (key.getState(state) === key.getState(before)) return;
            isAsked = true;
            queueMicrotask(() => {
              isAsked = false;
            });
          },
        }),
        props: { handleScrollToSelection: () => !isAsked },
      }),
    ];
  },
});
