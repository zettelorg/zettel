import { type Editor, Extension, getMarkRange, getMarkType } from "@tiptap/core";
import type { ResolvedPos } from "@tiptap/pm/model";
import { type EditorState, Plugin, PluginKey, TextSelection } from "@tiptap/pm/state";

import { parseHref } from "../../schema/href";
import { createStore, type Store } from "../store";

/** A stretch of text, by its two ends. */
export interface Range {
  from: number;
  to: number;
}

/** A link in the text: where it is and where it leads. `null` for an address that is refused. */
export interface LinkAt extends Range {
  href: string | null;
}

export interface Formatting {
  /** Text that is marked and can be formatted: not code, and not whole blocks. */
  marked: Range | null;
  /** The link the caret stands in. */
  link: LinkAt | null;
}

const NOTHING: Formatting = { marked: null, link: null };

const key = new PluginKey<Formatting>("formatting");

export const formattingOf = (state: EditorState): Formatting => key.getState(state) ?? NOTHING;

const holdsMarks = ($pos: ResolvedPos): boolean =>
  $pos.parent.inlineContent && !$pos.parent.type.spec.code;

/** The link around a position, if there is one. */
export function linkAround(state: EditorState, $pos: ResolvedPos): LinkAt | null {
  const type = getMarkType("link", state.schema);
  const range = getMarkRange($pos, type);
  if (!range) return null;
  const mark = state.doc.nodeAt(range.from)?.marks.find((one) => one.type === type);
  return { ...range, href: parseHref(mark?.attrs["href"]) };
}

function read(state: EditorState): Formatting {
  const { selection } = state;
  if (!(selection instanceof TextSelection)) return NOTHING;
  const { $from, $to, empty } = selection;
  if (!empty) {
    return holdsMarks($from) && holdsMarks($to)
      ? { marked: { from: selection.from, to: selection.to }, link: null }
      : NOTHING;
  }
  const link = holdsMarks($from) ? linkAround(state, $from) : null;
  return link ? { marked: null, link } : NOTHING;
}

/** What the bar and the link editor of one editor show. Nothing of it is in the document. */
export interface FormatState {
  /** The link that is being written, or `null`. An empty `href` is a new one. */
  editing: Store<LinkAt | null>;
  /** True while the mouse marks text: the bar waits until the button is let go. */
  isMarking: Store<boolean>;
  /** Counts the requests to put the focus in the bar. */
  focusBar: Store<number>;
}

export const createFormatState = (): FormatState => ({
  editing: createStore<LinkAt | null>(null),
  isMarking: createStore(false),
  focusBar: createStore(0),
});

/** Opens the link editor for the marked text, or for the link with the caret. */
export function editLink(editor: Editor, { editing }: FormatState): boolean {
  const { marked, link } = formattingOf(editor.state);
  if (link) editing.set(link);
  else if (marked) {
    const inside = linkAround(editor.state, editor.state.doc.resolve(marked.from + 1));
    editing.set({ ...marked, href: inside?.href ?? "" });
  }
  return marked !== null || link !== null;
}

function watchMouse(editor: Editor, { isMarking }: FormatState) {
  const down = (event: MouseEvent) => {
    if (event.target instanceof Node && editor.view.dom.contains(event.target)) isMarking.set(true);
  };
  const up = () => isMarking.set(false);
  document.addEventListener("mousedown", down);
  document.addEventListener("mouseup", up);
  return {
    destroy: () => {
      document.removeEventListener("mousedown", down);
      document.removeEventListener("mouseup", up);
    },
  };
}

/** Opens what a link leads to, in a new tab that knows nothing of this one. */
export function follow(href: string | null): void {
  if (href !== null) window.open(href, "_blank", "noopener,noreferrer");
}

/**
 * Says what can be formatted now: the marked text, or the link with the caret. While nothing is
 * marked this is one comparison per key press.
 */
export const Formatting = Extension.create<{ state: FormatState | null }>({
  name: "formatting",
  addOptions: () => ({ state: null }),
  addKeyboardShortcuts() {
    const { editor } = this;
    const { state } = this.options;
    if (!state) return {};
    return {
      "Mod-k": () => editLink(editor, state),
      // The bar is beside the text, not in it: this is the way to it without a mouse.
      "Alt-F10": () => {
        const isShown = formattingOf(editor.state).marked !== null;
        if (isShown) state.focusBar.set(state.focusBar.get() + 1);
        return isShown;
      },
    };
  },
  addProseMirrorPlugins() {
    const { editor } = this;
    const { state } = this.options;
    return [
      new Plugin<Formatting>({
        key,
        state: {
          init: (_, editorState) => read(editorState),
          apply: (tr, value, _before, editorState) =>
            tr.docChanged || tr.selectionSet ? read(editorState) : value,
        },
        view: () => (state ? watchMouse(editor, state) : {}),
        props: {
          // A click with Ctrl or Cmd follows a link; a plain one puts the caret there.
          handleClick: (view, pos, event) => {
            const isAsked = event.ctrlKey || event.metaKey || !view.editable;
            const link = isAsked ? linkAround(view.state, view.state.doc.resolve(pos)) : null;
            follow(link?.href ?? null);
            return link !== null;
          },
        },
      }),
    ];
  },
});
