import { type AnyExtension, type Editor, Extension } from "@tiptap/core";
import { type EditorState, Plugin, type Transaction } from "@tiptap/pm/state";
import { DecorationSet } from "@tiptap/pm/view";

/** What draws something over the text of a page, such as the colours of code. It writes nothing. */
export interface Drawing {
  /** What is drawn on the page as it is now: after a change of it, or, without one, from the start. */
  draw: (state: EditorState, was?: { tr: Transaction; now: DecorationSet }) => DecorationSet;
  /**
   * Whether what is drawn is right once a change is in the shared document as well. If not, all is
   * drawn anew before anybody sees it. For what only the document can tell.
   */
  isRight?: (state: EditorState, now: DecorationSet) => boolean;
  /** It is there, until the result is called. `again` draws all anew, and `check` does if it is not right. */
  begin?: (again: () => void, check: () => void) => () => void;
}

/** When a drawing is fetched, and how. */
export interface Fetching {
  wanted: (state: EditorState) => boolean;
  load: (editor: Editor) => Promise<Drawing>;
}

/** One drawing on one page: nothing until it has come, and right from then on. */
class Later {
  readonly plugin: Plugin<DecorationSet>;
  private readonly name: string;
  private readonly editor: Editor;
  private readonly fetching: Fetching;
  private drawing: Drawing | null = null;
  private end: (() => void) | undefined;
  private isAsked = false;

  constructor(name: string, editor: Editor, fetching: Fetching) {
    this.name = name;
    this.editor = editor;
    this.fetching = fetching;
    const shown = (state: EditorState) => this.plugin.getState(state);
    this.plugin = new Plugin<DecorationSet>({
      state: {
        init: () => DecorationSet.empty,
        apply: (tr, now, _before, state) => {
          const was = tr.getMeta(name) === true ? undefined : { tr, now };
          return this.drawing?.draw(state, was) ?? now;
        },
      },
      view: ({ state }) => {
        this.ask(state);
        return {
          update: (view, before) => {
            this.ask(view.state);
            if (view.state.doc !== before.doc) this.check();
          },
          destroy: () => this.end?.(),
        };
      },
      props: { decorations: shown },
    });
  }

  private ask(state: EditorState): void {
    if (this.isAsked || !this.fetching.wanted(state)) return;
    this.isAsked = true;
    this.fetching.load(this.editor).then(this.arrived, () => undefined);
  }

  private readonly arrived = (made: Drawing): void => {
    if (this.editor.isDestroyed) return;
    this.drawing = made;
    this.end = made.begin?.(this.again, this.check);
    this.again();
  };

  private readonly again = (): void => {
    const { editor, name } = this;
    if (!editor.isDestroyed) editor.view.dispatch(editor.state.tr.setMeta(name, true));
  };

  private readonly check = (): void => {
    const { state } = this.editor;
    const now = this.plugin.getState(state);
    if (now && this.drawing?.isRight?.(state, now) === false) this.again();
  };
}

/**
 * A drawing that is a file of its own, fetched once a page wants it. The page is whole without it,
 * and stays so if it cannot be fetched, as when the connection is gone.
 */
export const drawnLater = (name: string, fetching: Fetching): AnyExtension =>
  Extension.create({
    name,
    addProseMirrorPlugins() {
      return [new Later(name, this.editor, fetching).plugin];
    },
  });
