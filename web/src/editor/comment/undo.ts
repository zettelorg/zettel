import { Extension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import {
  type Command,
  type EditorState,
  Plugin,
  PluginKey,
  type SelectionBookmark,
  type Transaction,
} from "@tiptap/pm/state";

/**
 * Undo for a comment that is being written. The text of a page has the undo of its shared
 * document, and the build leaves ProseMirror's own history out for that (`noHistory.ts`): a
 * comment is in no shared document, and is short enough to be kept whole for each step back.
 *
 * A step is a word with the space before it: what is typed one letter behind the other, up to
 * the space after the next word. No clock decides where a step ends, so the same keys always undo
 * the same.
 */

/** The comment as it was at one moment. */
interface Past {
  doc: Node;
  selection: SelectionBookmark;
}

interface Steps {
  done: readonly Past[];
  undone: readonly Past[];
  /** Where the letters of the newest step end: what is typed right there belongs to it. */
  end: number | null;
}

const key = new PluginKey<Steps>("commentUndo");

/** So many steps back, and no more. */
const DEEPEST = 100;

/** Stands for anything in a line that is no letter. */
const NOT_TEXT = "\ufffc";

/** The steps that an undo or a redo leaves, for the transaction that makes it. */
const left = new WeakMap<Transaction, Steps>();

const pastOf = ({ doc, selection }: EditorState): Past => ({
  doc,
  selection: selection.getBookmark(),
});

/** Letters that a transaction put somewhere, and nothing else that it did. */
interface Run {
  from: number;
  to: number;
  letters: string;
}

function typed(tr: Transaction): Run | null {
  const [map, ...more] = tr.mapping.maps;
  if (map === undefined || more.length > 0) return null;
  const changes: { from: number; to: number; replaced: boolean }[] = [];
  map.forEach((oldStart, oldEnd, from, to) => {
    changes.push({ from, to, replaced: oldEnd > oldStart });
  });
  const [only] = changes;
  if (only === undefined || changes.length > 1 || only.replaced) return null;
  const letters = tr.doc.textBetween(only.from, only.to, NOT_TEXT, NOT_TEXT);
  return letters === "" || letters.includes(NOT_TEXT) ? null : { ...only, letters };
}

/** A space behind a letter: the word before it is done, and the next step begins with the space. */
function beginsAWord({ from, letters }: Run, { doc }: EditorState): boolean {
  if (!/^\s/u.test(letters)) return false;
  const last = doc.textBetween(Math.max(0, from - 1), from, NOT_TEXT, NOT_TEXT);
  return /^\S$/u.test(last);
}

function apply(tr: Transaction, steps: Steps, before: EditorState): Steps {
  const moved = left.get(tr);
  if (moved !== undefined) return moved;
  // A caret that goes elsewhere ends the word, and one that is put where it stands does not.
  if (!tr.docChanged) return tr.selection.head === steps.end ? steps : { ...steps, end: null };
  // What the field begins with is no step: nothing was there before it.
  if (tr.getMeta("addToHistory") === false) return { ...steps, end: null };
  const run = typed(tr);
  const goesOn = run !== null && run.from === steps.end && !beginsAWord(run, before);
  const done = goesOn ? steps.done : [...steps.done, pastOf(before)].slice(-DEEPEST);
  return { done, undone: [], end: run?.to ?? null };
}

/** One step back, or forward again. */
const step =
  (direction: "back" | "forward"): Command =>
  (state, dispatch) => {
    const steps = key.getState(state);
    const from = direction === "back" ? steps?.done : steps?.undone;
    const past = from?.at(-1);
    if (steps === undefined || from === undefined || past === undefined) return false;
    if (dispatch === undefined) return true;
    const tr = state.tr.replaceWith(0, state.doc.content.size, past.doc.content);
    tr.setSelection(past.selection.resolve(tr.doc));
    const rest = from.slice(0, -1);
    const now = pastOf(state);
    left.set(
      tr,
      direction === "back"
        ? { done: rest, undone: [...steps.undone, now], end: null }
        : { done: [...steps.done, now], undone: rest, end: null },
    );
    dispatch(tr.scrollIntoView());
    return true;
  };

/** Ctrl or ⌘ Z takes the last step back, with Shift, or Ctrl Y, it comes again. */
export const Undo = Extension.create({
  name: "commentUndo",
  addProseMirrorPlugins: () => [
    new Plugin<Steps>({
      key,
      state: { init: () => ({ done: [], undone: [], end: null }), apply },
    }),
  ],
  addKeyboardShortcuts() {
    const run = (direction: "back" | "forward") => () => {
      const { state, view } = this.editor;
      return step(direction)(state, (tr) => view.dispatch(tr));
    };
    return { "Mod-z": run("back"), "Shift-Mod-z": run("forward"), "Mod-y": run("forward") };
  },
});
