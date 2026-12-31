import { type AnyExtension, type Editor, Extension } from "@tiptap/core";
import { type EditorState, Plugin, type Transaction } from "@tiptap/pm/state";
import { DecorationSet } from "@tiptap/pm/view";

/** What draws something over the text of a page, such as the colours of code. It writes nothing. */
export interface Drawing {
  /** What is drawn on the page as it is now: after a change of it, or, without one, from the start. */
  draw: (state: EditorState, was?: { tr: Transaction; now: DecorationSet }) => DecorationSet;
  /** It is there, until the result is called. `again` draws everything anew. */
  begin?: (again: () => void) => () => void;
}

/** When a drawing is fetched, and how. */
export interface Fetching {
  wanted: (state: EditorState) => boolean;
  load: (editor: Editor) => Promise<Drawing>;
}

/**
 * A drawing that is a file of its own, fetched once a page wants it. The page is whole without it,
 * and stays so if it cannot be fetched, as when the connection is gone.
 */
export const drawnLater = (name: string, { wanted, load }: Fetching): AnyExtension =>
  Extension.create({
    name,
    addProseMirrorPlugins() {
      const { editor } = this;
      let drawing: Drawing | null = null;
      let end: (() => void) | undefined;
      let isAsked = false;
      const again = () => {
        if (!editor.isDestroyed) editor.view.dispatch(editor.state.tr.setMeta(name, true));
      };
      const arrived = (made: Drawing) => {
        if (editor.isDestroyed) return;
        drawing = made;
        end = made.begin?.(again);
        again();
      };
      const ask = ({ state }: { state: EditorState }) => {
        if (isAsked || !wanted(state)) return;
        isAsked = true;
        load(editor).then(arrived, () => undefined);
      };
      return [
        new Plugin<DecorationSet>({
          state: {
            init: () => DecorationSet.empty,
            apply: (tr, now, _before, state) =>
              drawing?.draw(state, tr.getMeta(name) === true ? undefined : { tr, now }) ?? now,
          },
          view: (view) => {
            ask(view);
            return { update: ask, destroy: () => end?.() };
          },
          props: {
            decorations(state) {
              return this.getState(state);
            },
          },
        }),
      ];
    },
  });
