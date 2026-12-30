import { type Editor, Extension, getMarkType } from "@tiptap/core";
import { type EditorState, Plugin, TextSelection, type Transaction } from "@tiptap/pm/state";

import { limits } from "@/api/limits";

import { setLink } from "../format/marks";
import { keep, type Kept, type Range, rangeOf } from "../kept";
import { asAddress } from "../paste/address";
import { canEdit, runAsStep } from "../steps";

/** Stands for anything in a line that is no text, such as a page link. */
export const NOT_TEXT = "\ufffc";

/** No address is longer, with the brackets around it. A longer word is not looked at. */
const LONGEST = limits.link_chars + 16;

const OPENS = /^[([{<"'“‘«]*/u;
const CLOSES = /[.,;:!?\]}>"'”’»]+$/u;

const count = (text: string, sign: string): number => text.split(sign).length - 1;

/**
 * A word without the marks of the sentence behind it. A bracket is one of them only when the
 * address did not open it: ".../Rome_(city)" keeps its own.
 */
function withoutMarks(word: string): string {
  let text = word.replace(CLOSES, "");
  while (text.endsWith(")") && count(text, ")") > count(text, "(")) {
    text = text.slice(0, -1).replace(CLOSES, "");
  }
  return text;
}

interface Typed {
  range: Range;
  href: string;
}

/** Not what is written as code, and not what is a link already. */
function mayBecomeLink({ doc, schema }: EditorState, { from, to }: Range): boolean {
  return !["code", "link"].some((name) => doc.rangeHasMark(from, to, getMarkType(name, schema)));
}

/**
 * The address that the word before `end` is, if it is one. As for pasted text, a file name or a
 * number is none: it needs a scheme, "www." or a path. The brackets and the full stop of the
 * sentence around it are not part of it. Never in code.
 */
export function addressBefore(state: EditorState, end: number): Typed | null {
  const $end = state.doc.resolve(end);
  const { parent } = $end;
  if (!parent.inlineContent || parent.type.spec.code) return null;
  const offset = $end.parentOffset;
  const before = parent.textBetween(Math.max(0, offset - LONGEST), offset, NOT_TEXT, NOT_TEXT);
  const word = /[^\s\ufffc]*$/u.exec(before)?.[0] ?? "";
  const lead = OPENS.exec(word)?.[0].length ?? 0;
  const text = withoutMarks(word.slice(lead));
  const href = asAddress(text);
  if (href === null) return null;
  const from = end - word.length + lead;
  const range = { from, to: from + text.length };
  return mayBecomeLink(state, range) ? { range, href } : null;
}

const caretOf = ({ selection }: EditorState): number | null =>
  selection instanceof TextSelection && selection.empty ? selection.from : null;

/** Enter by itself or with Shift, and not as a key of an input method. */
const isEnter = (event: KeyboardEvent): boolean =>
  event.key === "Enter" && !event.ctrlKey && !event.metaKey && !event.altKey && !event.isComposing;

/** The link is a step of its own: one undo gives the plain text back, and keeps what ended it. */
function linkTyped(editor: Editor, range: Range | null, href: string): void {
  const text = range && editor.state.doc.textBetween(range.from, range.to, NOT_TEXT, NOT_TEXT);
  // Whoever read the key may have linked it already, or more of it.
  if (range && text !== null && asAddress(text) === href && mayBecomeLink(editor.state, range))
    runAsStep(editor, "typedLink", setLink(range, href));
}

/** Whether a space was typed just now, with the caret behind it. */
function spaceBefore(state: EditorState): number | null {
  const caret = caretOf(state);
  if (caret === null || caret < 1) return null;
  return state.doc.textBetween(caret - 1, caret) === " " ? caret - 1 : null;
}

/**
 * Lets everything else that reads a key have it first. They are asked through the editor, which
 * asks this plugin too: while it waits for them, it stays out.
 */
function createTurns() {
  let isWaiting = false;
  return {
    isWaiting: () => isWaiting,
    others: (ask: () => unknown): boolean => {
      isWaiting = true;
      try {
        return ask() === true;
      } finally {
        isWaiting = false;
      }
    },
  };
}

type Turns = ReturnType<typeof createTurns>;

/** The address that the caret stands behind, held by its letters: Enter makes new blocks of the line. */
function heldAtCaret(state: EditorState): { kept: Kept; href: string } | null {
  const caret = caretOf(state);
  const typed = caret === null ? null : addressBefore(state, caret);
  const kept = typed && keep(state, typed.range);
  return typed && kept ? { kept, href: typed.href } : null;
}

/**
 * Enter behind an address: the key does what it does anyway, in whatever else reads it, and then
 * the address is linked where its letters are by then.
 */
function onEnter(editor: Editor, turns: Turns, event: KeyboardEvent): boolean {
  const { view } = editor;
  if (turns.isWaiting() || !isEnter(event) || view.composing || !canEdit(editor)) return false;
  const held = heldAtCaret(view.state);
  if (!held) return false;
  const isTaken = turns.others(() => view.someProp("handleKeyDown", (key) => key(view, event)));
  linkTyped(editor, rangeOf(view.state, held.kept), held.href);
  return isTaken;
}

/** A space behind an address: the space is typed as ever, and then the address is linked. */
function onSpace(editor: Editor, turns: Turns, at: number, insert: () => Transaction): boolean {
  const { view } = editor;
  if (turns.isWaiting() || !canEdit(editor) || !addressBefore(view.state, at)) return false;
  const isTaken = turns.others(() =>
    view.someProp("handleTextInput", (input) => input(view, at, at, " ", insert)),
  );
  if (!isTaken) view.dispatch(insert());
  const end = spaceBefore(view.state);
  const typed = end === null ? null : addressBefore(view.state, end);
  if (typed) linkTyped(editor, typed.range, typed.href);
  return true;
}

/** The plugin of the extension below. */
export function typedLinks(editor: Editor): Plugin {
  const turns = createTurns();
  return new Plugin({
    props: {
      handleTextInput: (_view, from, to, text, insert) =>
        text === " " && from === to && onSpace(editor, turns, from, insert),
      handleKeyDown: (_view, event) => onEnter(editor, turns, event),
    },
  });
}

/** An address that is typed becomes a link with the space or the Enter behind it. */
export const TypedLinks = Extension.create({
  name: "typedLinks",
  priority: 990,
  addProseMirrorPlugins() {
    return [typedLinks(this.editor)];
  },
});
