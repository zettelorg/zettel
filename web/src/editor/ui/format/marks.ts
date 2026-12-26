import { type Editor, getMarkType } from "@tiptap/core";
import type { Command } from "@tiptap/pm/state";

import type { BlockColor } from "@/api/types";

import { asOneStep, runAsStep } from "../steps";
import type { Range } from "./range";

/** The marks with a button of their own, and the key that does the same. */
export const SIMPLE_MARKS = [
  { name: "bold", label: "Bold", shortcut: "Ctrl B" },
  { name: "italic", label: "Italic", shortcut: "Ctrl I" },
  { name: "underline", label: "Underline", shortcut: "Ctrl U" },
  { name: "strike", label: "Strikethrough", shortcut: "Ctrl Shift S" },
  { name: "code", label: "Code", shortcut: "Ctrl E" },
] as const;

export type SimpleMark = (typeof SIMPLE_MARKS)[number]["name"];

export function toggleMark(editor: Editor, name: SimpleMark): void {
  asOneStep(editor, () => editor.chain().focus().toggleMark(name).run());
}

/** Which of the two colours of text: its own, or the one behind it. */
export type ColourPart = "text" | "background";

/** The colours of the marked text. `null` is the colour text has by itself. */
export function coloursOf(editor: Editor): Record<ColourPart, BlockColor | null> {
  const { text, background }: Record<string, unknown> = editor.getAttributes("color");
  const known = (value: unknown): BlockColor | null =>
    value === "grey" ||
    value === "blue" ||
    value === "green" ||
    value === "amber" ||
    value === "rose" ||
    value === "violet"
      ? value
      : null;
  return { text: known(text), background: known(background) };
}

/** Colours the marked text. With neither colour left, the mark goes. */
export function paintText(editor: Editor, part: ColourPart, color: BlockColor | null): void {
  const next = { ...coloursOf(editor), [part]: color };
  const isPlain = next.text === null && next.background === null;
  asOneStep(editor, () => {
    const chain = editor.chain().focus();
    if (isPlain) chain.unsetMark("color").run();
    else chain.setMark("color", next).run();
  });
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

export const applyLink = (editor: Editor, range: Range, href: string | null): void => {
  runAsStep(editor, href === null ? removeLink(range) : setLink(range, href));
  editor.view.focus();
};
