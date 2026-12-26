import { Extension } from "@tiptap/core";
import { type Command, type EditorState, TextSelection } from "@tiptap/pm/state";

const TAB = "\t";
/** As wide as a tab is drawn: a line that was indented with spaces loses that many. */
const TAB_SIZE = 4;

/** The code block that holds all of the selection, and where its text begins. */
function codeAround({ selection }: EditorState) {
  const { $from, $to } = selection;
  const isInside = $from.sameParent($to) && $from.parent.type.spec.code === true;
  if (!(selection instanceof TextSelection) || !isInside) return null;
  return { text: $from.parent.textContent, start: $from.start() };
}

/**
 * Where the lines begin that the selection reaches into, counted in the text of the block. A line
 * that the selection only touches the start of is not one of them.
 */
function lineStarts(text: string, from: number, to: number): number[] {
  const first = text.lastIndexOf("\n", from - 1) + 1;
  const starts = [first];
  for (
    let at = text.indexOf("\n", first);
    at !== -1 && at + 1 < to;
    at = text.indexOf("\n", at + 1)
  ) {
    starts.push(at + 1);
  }
  return starts;
}

/** Tab: a tab at the caret, or one in front of every selected line. */
export const indentCode: Command = (state, dispatch) => {
  const code = codeAround(state);
  if (!code) return false;
  const { from, to, empty } = state.selection;
  const { tr } = state;
  if (empty) {
    dispatch?.(tr.insertText(TAB).scrollIntoView());
    return true;
  }
  const starts = lineStarts(code.text, from - code.start, to - code.start);
  for (const at of starts.toReversed()) tr.insertText(TAB, code.start + at);
  dispatch?.(tr.scrollIntoView());
  return true;
};

/** How much of the start of a line one level of indent is: a tab, or up to four spaces. */
function levelAt(text: string, at: number): number {
  if (text.startsWith(TAB, at)) return 1;
  const spaces = /^ */.exec(text.slice(at, at + TAB_SIZE))?.[0].length ?? 0;
  return spaces;
}

/** Shift-Tab: every selected line, or the line with the caret, loses one level. */
export const outdentCode: Command = (state, dispatch) => {
  const code = codeAround(state);
  if (!code) return false;
  const { from, to } = state.selection;
  const { tr } = state;
  for (const at of lineStarts(code.text, from - code.start, to - code.start).toReversed()) {
    const size = levelAt(code.text, at);
    if (size > 0) tr.delete(code.start + at, code.start + at + size);
  }
  // In code the key never means the block: with nothing to take away, nothing happens.
  if (tr.docChanged) dispatch?.(tr.scrollIntoView());
  return true;
};

/** Mod-A: the code of this block first. With all of it selected, the key selects the page. */
export const selectCode: Command = (state, dispatch) => {
  const code = codeAround(state);
  if (!code) return false;
  const end = code.start + code.text.length;
  const { from, to } = state.selection;
  if (from === code.start && to === end) return false;
  dispatch?.(state.tr.setSelection(TextSelection.create(state.doc, code.start, end)));
  return true;
};

const KEYS: Record<string, Command> = {
  Tab: indentCode,
  "Shift-Tab": outdentCode,
  "Mod-a": selectCode,
};

/**
 * In code, Tab is a tab. Everywhere else it moves the block a level deeper, which the handle and the
 * keys for whole blocks still do for a code block.
 */
export const CodeKeys = Extension.create({
  name: "codeKeys",
  priority: 970,
  addKeyboardShortcuts() {
    const { editor } = this;
    return Object.fromEntries(
      Object.entries(KEYS).map(([name, command]) => [
        name,
        () => command(editor.state, (tr) => editor.view.dispatch(tr), editor.view),
      ]),
    );
  },
});
