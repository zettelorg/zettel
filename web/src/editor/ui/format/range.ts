import { type Editor, Extension, getMarkRange, getMarkType } from "@tiptap/core";
import type { ResolvedPos } from "@tiptap/pm/model";
import { type EditorState, Plugin, PluginKey, TextSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";

import { openLink } from "@/lib/windows";
import { showToast } from "@/ui";

import { parseHref } from "../../schema/href";
import { keep, type Kept, type Range } from "../kept";
import { wantWhenIdle } from "../lazy";
import { canEdit } from "../steps";
import { createStore, type Store } from "../store";
import type { LazyFormat } from "./lazy";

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

/** The text that is marked and can be formatted, for what floats at it. */
export const markedText = (state: EditorState): Range | null => formattingOf(state).marked;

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

/**
 * A link that is being written. Its text is held by the letters themselves and looked up when it
 * is needed: the field stays open while others write, and positions would be those of an older page.
 */
export interface LinkEdit {
  kept: Kept;
  /** Where the link leads so far. Empty for a new one, `null` for an address that is refused. */
  href: string | null;
  /** What was typed for it before its field was drawn: the field begins with that. */
  typed?: string;
}

/** What the bar and the link editor of one editor show. Nothing of it is in the document. */
export interface FormatState {
  /** The link that is being written, or `null`. */
  editing: Store<LinkEdit | null>;
  /** True while the mouse marks text: the bar waits until the button is let go. */
  isMarking: Store<boolean>;
  /** Counts the requests to put the focus in the bar. */
  focusBar: Store<number>;
}

export const createFormatState = (): FormatState => ({
  editing: createStore<LinkEdit | null>(null),
  isMarking: createStore(false),
  focusBar: createStore(0),
});

/**
 * Opens the link editor for the marked text, or for the link with the caret. Not on a page that
 * may only be read. Tells whether it opened.
 */
export function editLink(editor: Editor, { editing }: FormatState): boolean {
  const { state } = editor;
  const { marked, link } = formattingOf(state);
  const range = link ?? marked;
  const kept = range && canEdit(editor) ? keep(state, range) : null;
  if (!range || !kept) return false;
  const inside = linkAround(state, state.doc.resolve(range.from + 1));
  editing.set({ kept, href: link ? link.href : (inside?.href ?? "") });
  return true;
}

/**
 * Closes the field of a link on a page that may no longer be changed. Nothing else closes it for the
 * person who types in it: with the field gone the next letters of the address would go into the page.
 * A field whose text is gone says so itself.
 */
function closeWhenReadOnly(editor: Editor, { editing }: FormatState): void {
  if (editing.get() && !canEdit(editor)) editing.set(null);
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

export const UNFETCHED = "The field for links could not be loaded";

/**
 * For a field that was asked for by its key before what draws it has been fetched. The link is
 * being written from that key press on, and its field opens for it when it has come. When it cannot
 * be fetched the link is given up, and the person is told so once, however often they asked.
 */
function fieldLater(editor: Editor, { editing }: FormatState, lazy: LazyFormat): () => void {
  let isAwaited = false;
  const settled = () => {
    isAwaited = false;
  };
  return () => {
    lazy.demand();
    if (isAwaited || lazy.here()) return;
    isAwaited = true;
    lazy.whenHere(settled, () => {
      settled();
      if (editor.isDestroyed) return;
      editing.set(null);
      showToast({ title: UNFETCHED, description: "Try again in a moment.", tone: "danger" });
    });
  };
}

/**
 * Fetches what draws the bar and the link editor: when the browser has nothing else to do after
 * the page has opened, so that they are here when text is first marked, and at once when text is
 * marked or the caret stands in a link before that. A page that is closed first fetches nothing.
 */
function fetching(view: EditorView, lazy: LazyFormat) {
  const isAsked = (state: EditorState) => formattingOf(state) !== NOTHING;
  if (isAsked(view.state)) lazy.demand();
  return {
    update: ({ state }: EditorView, before: EditorState) => {
      if (isAsked(state) && !isAsked(before)) lazy.demand();
    },
    destroy: wantWhenIdle(lazy),
  };
}

/** Opens what a link leads to, in a new tab that knows nothing of this one (`openLink`). */
export function follow(href: string | null): void {
  if (href !== null) openLink(href);
}

/**
 * Says what can be formatted now: the marked text, or the link with the caret. While nothing is
 * marked this is one comparison per key press.
 */
export const Formatting = Extension.create<{
  state: FormatState | null;
  /** How far what draws the bar and the link editor is fetched. Without it nothing fetches them. */
  lazy: LazyFormat | null;
}>({
  name: "formatting",
  addOptions: () => ({ state: null, lazy: null }),
  // A page that may no longer be changed says so without a transaction.
  onUpdate() {
    if (this.options.state) closeWhenReadOnly(this.editor, this.options.state);
  },
  // Whoever goes back into the text has left the field, and would not see what Apply did there.
  onFocus() {
    this.options.state?.editing.set(null);
  },
  addKeyboardShortcuts() {
    const { editor } = this;
    const { state, lazy } = this.options;
    if (!state) return {};
    const later = lazy ? fieldLater(editor, state, lazy) : null;
    return {
      "Mod-k": () => {
        const isOpen = editLink(editor, state);
        if (isOpen) later?.();
        return isOpen;
      },
      // The bar is beside the text, not in it: this is the way to it without a mouse. A bar that
      // is still to come takes no focus: by then it would be taken from whatever came after.
      "Alt-F10": () => {
        const isHere = lazy?.here() !== null;
        const isShown = isHere && formattingOf(editor.state).marked !== null && canEdit(editor);
        if (isShown) state.focusBar.set(state.focusBar.get() + 1);
        return isShown;
      },
    };
  },
  addProseMirrorPlugins() {
    const { editor } = this;
    const { state, lazy } = this.options;
    return [
      ...(lazy ? [new Plugin({ view: (view) => fetching(view, lazy) })] : []),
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
