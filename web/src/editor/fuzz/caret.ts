import { type EditorState, TextSelection } from "@tiptap/pm/state";

import { wholePosition } from "./client";
import { isEqualLetter } from "./tally";
import { TRACKED } from "./trace";
import { onlyPlace, readView, type View } from "./view";

/** The characters around a caret, nearest first on both sides. */
interface Around {
  before: string[];
  after: string[];
}

function charactersAround({ selection }: EditorState): Around | null {
  if (!(selection instanceof TextSelection) || !selection.empty) return null;
  const { parent, parentOffset } = selection.$from;
  const [from, to] = [Math.max(parentOffset - 1, 0), parentOffset + 1];
  // A letter that other lines have as well does not tell where the caret was.
  const beside = parent.textBetween(from, Math.min(to, parent.content.size));
  if (Array.from(beside).some(isEqualLetter)) return null;
  const around: Around = { before: [], after: [] };
  parent.forEach((node, offset) => {
    const link: unknown = node.attrs["pageId"];
    const text = node.text ?? (typeof link === "string" ? link : "");
    for (const { 0: char, index } of text.matchAll(TRACKED)) {
      const at = offset + (node.isText ? index : 0);
      if (at < parentOffset) around.before.unshift(char);
      else around.after.push(char);
    }
  });
  return around;
}

/** Whether one end of the selection is in the middle of an emoji, or between a letter and its accent. */
export const isInsideCharacter = ({ doc, selection }: EditorState): boolean =>
  selection instanceof TextSelection &&
  [selection.anchor, selection.head].some((pos) => wholePosition(doc, pos) !== pos);

/** Where somebody was about to type. */
export interface CaretPlace {
  around: Around;
  view: View;
}

export function caretPlace(state: EditorState): CaretPlace | null {
  const around = charactersAround(state);
  return around && { around, view: readView(state.doc) };
}

/**
 * What is wrong with the caret after somebody else's change, or null. It has to stay next to the
 * character on one side of it, wherever that went, or at the end of the line. Only text it has not seen may come in between.
 */
export function misplacedCaret({ around, view }: CaretPlace, state: EditorState): string | null {
  const now = charactersAround(state);
  if (!now) return null;
  const present = readView(state.doc);
  const sides = [
    [around.before[0], now.before],
    [around.after[0], now.after],
  ] as const;
  // Of two copies the caret may have been in the one that is gone.
  const left = sides.filter(([char]) => char !== undefined && present.has(char));
  // Two people who put page links into one text change the order of those.
  const isText = (char: string) => present.get(char)?.some(({ isLink }) => !isLink) ?? false;
  if (!left.some(([char = ""]) => onlyPlace(view, char) && isText(char))) return null;
  const [last] = around.before;
  const wasAtEnd = around.after.length === 0 && now.after.length === 0;
  if (wasAtEnd && last !== undefined && now.before.includes(last)) return null;
  const isNextTo = left.some(([char, side]) => side.find((other) => view.has(other)) === char);
  const shown = ({ before, after }: Around) => `${before[0] ?? ""}|${after[0] ?? ""}`;
  return isNextTo ? null : `${shown(around)}, and now ${shown(now)}`;
}
