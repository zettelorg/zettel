import type { Editor } from "@tiptap/core";
import { NodeSelection } from "@tiptap/pm/state";
import type { KeyboardEvent } from "react";
import { focusText } from "../../focusText";

/** What in a block that holds a file is worked by itself: a button, a field, a link, a player, the handle for the width. */
export const CONTROLS = 'button, input, a, audio, video, [role="slider"]';

/** A block as its controls reach it: the editor it is in, and where it is now. */
export interface Reached {
  editor: Editor;
  getPos: () => number | undefined;
}

/** Gives the keyboard back to the text, with the block chosen as it was when its controls were entered. */
export function backToText({ editor, getPos }: Reached): void {
  const pos = getPos();
  const { state, view } = editor;
  if (pos !== undefined) view.dispatch(state.tr.setSelection(NodeSelection.create(state.doc, pos)));
  focusText(editor);
}

/** Escape in a control of the block leaves the block. */
export const leaveOnEscape = (block: Reached) => (event: KeyboardEvent) => {
  if (event.key !== "Escape") return;
  event.stopPropagation();
  backToText(block);
};
