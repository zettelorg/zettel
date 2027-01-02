import { type Editor, getMarkType } from "@tiptap/core";
import type { MarkType, Node } from "@tiptap/pm/model";
import {
  type Command,
  type EditorState,
  Selection,
  TextSelection,
  type Transaction,
} from "@tiptap/pm/state";

import type { BlockColor } from "@/api/types";
import { modKey } from "@/lib/platform";

import { focusText } from "../../focusText";
import { type Kept, type Range, rangeOf } from "../kept";
import { asOneStep, runAsStep } from "../steps";
import { asColour } from "./colours";

/** A shortcut as it is printed on this keyboard: "Ctrl K", and "⌘ K" on a Mac. */
export const withMod = (keys: string): string => `${modKey()} ${keys}`;

/** The marks with a button of their own, and what is pressed with Ctrl or ⌘ to do the same. */
export const SIMPLE_MARKS = [
  { name: "bold", label: "Bold", keys: "B" },
  { name: "italic", label: "Italic", keys: "I" },
  { name: "underline", label: "Underline", keys: "U" },
  { name: "strike", label: "Strikethrough", keys: "Shift S" },
  { name: "code", label: "Code", keys: "E" },
  { name: "math", label: "Formula", keys: "Shift E" },
] as const;

export type SimpleMark = (typeof SIMPLE_MARKS)[number]["name"];

export function toggleMark(editor: Editor, name: SimpleMark): void {
  asOneStep(editor, "mark", () => editor.commands.toggleMark(name));
  focusText(editor);
}

/** Which of the two colours of text: its own, or the one behind it. */
export type ColourPart = "text" | "background";

/** Both colours of a piece of text. `null` is the colour text has by itself. */
type Colours = Record<ColourPart, BlockColor | null>;

function coloursAt(node: Node, type: MarkType): Colours {
  const attrs: Record<string, unknown> = type.isInSet(node.marks)?.attrs ?? {};
  return { text: asColour(attrs["text"]), background: asColour(attrs["background"]) };
}

interface Piece extends Range {
  node: Node;
}

/** The marked text, piece by piece: what has the same marks, and how much of it is marked. */
function markedPieces({ doc, selection: { from, to } }: EditorState): Piece[] {
  const pieces: Piece[] = [];
  doc.nodesBetween(from, to, (node, pos) => {
    if (!node.isInline) return;
    pieces.push({ node, from: Math.max(pos, from), to: Math.min(pos + node.nodeSize, to) });
  });
  return pieces;
}

/** The colours of the marked text: for each part the one that all of it has, else `null`. */
export function coloursOf(state: EditorState): Colours {
  const type = getMarkType("color", state.schema);
  const [first, ...rest] = markedPieces(state).map(({ node }) => coloursAt(node, type));
  const shared = (part: ColourPart): BlockColor | null =>
    first && rest.every((colours) => colours[part] === first[part]) ? first[part] : null;
  return { text: shared("text"), background: shared("background") };
}

/**
 * Colours the marked text. Only the part that is asked for changes, and each piece keeps the other
 * colour it has: one stretch may be blue and the next on amber. A piece with neither colour left
 * loses the mark.
 */
export const paint =
  (part: ColourPart, color: BlockColor | null): Command =>
  (state, dispatch) => {
    const type = getMarkType("color", state.schema);
    const { tr } = state;
    for (const { node, from, to } of markedPieces(state)) {
      const next = { ...coloursAt(node, type), [part]: color };
      if (next.text === null && next.background === null) tr.removeMark(from, to, type);
      else tr.addMark(from, to, type.create(next));
    }
    if (!tr.docChanged) return false;
    dispatch?.(tr);
    return true;
  };

export function paintText(editor: Editor, part: ColourPart, color: BlockColor | null): void {
  runAsStep(editor, "textColour", paint(part, color));
  focusText(editor);
}

/** Makes the text of the range a link. A mark: the text itself is not written again. */
export const setLink =
  ({ from, to }: Range, href: string): Command =>
  (state, dispatch) => {
    const type = getMarkType("link", state.schema);
    dispatch?.(state.tr.removeMark(from, to, type).addMark(from, to, type.create({ href })));
    return true;
  };

export const removeLink =
  ({ from, to }: Range): Command =>
  (state, dispatch) => {
    dispatch?.(state.tr.removeMark(from, to, getMarkType("link", state.schema)));
    return true;
  };

/**
 * Gives the keyboard back to the text after a field was open. Others may have written meanwhile, and
 * what is marked in the text by now need not be the words the field was for. Only those words stay
 * marked. Anything else becomes a caret, so that the next letter replaces nothing.
 */
export function backToText(editor: Editor, words: Range | null): void {
  const { state, view } = editor;
  const { selection } = state;
  const isWords = words !== null && selection.from === words.from && selection.to === words.to;
  if (!selection.empty && !isWords) {
    const caret = Selection.near(state.doc.resolve(words?.to ?? selection.to), -1);
    view.dispatch(state.tr.setSelection(caret));
  }
  focusText(editor);
}

/** The caret behind a stretch of text: where somebody goes on writing who has just linked it. */
export const behind = (tr: Transaction, { to }: Range): Transaction =>
  tr.setSelection(TextSelection.create(tr.doc, to));

/**
 * Sets or takes away the link of a stretch of text as it is now, and goes back to the text. Behind
 * a new link the writing goes on: the caret stands there, and the next letter is no part of it.
 */
export const applyLink = (editor: Editor, range: Range, href: string | null): void => {
  const linked: Command = (state, dispatch) =>
    href === null
      ? removeLink(range)(state, dispatch)
      : setLink(range, href)(state, dispatch && ((tr) => dispatch(behind(tr, range))));
  runAsStep(editor, "link", linked);
  backToText(editor, range);
};

/**
 * The same for a stretch that was held while a field was open: it is looked up now, and nothing is
 * written when its text is gone. Tells whether there was text to write to.
 */
export function linkKept(editor: Editor, kept: Kept, href: string | null): boolean {
  const range = rangeOf(editor.state, kept);
  if (range) applyLink(editor, range, href);
  return range !== null;
}
