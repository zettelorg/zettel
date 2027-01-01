import { Extension } from "@tiptap/core";
import type { EditorView } from "@tiptap/pm/view";

import { focusShown } from "@/lib/focus";
import { readBlocks, touchedRun } from "../../../flat/model";

/**
 * What of a block takes the keyboard first: the button that asks for the frame of another site,
 * the room of that frame once it is there, the card that is the link, and else the first button of
 * the block. The frame itself gets the keyboard from the reader alone: the Tab key leads from its
 * room into it.
 */
const FIRST = [
  ".blk-embed-ask button",
  ".blk-embed-room[tabindex]",
  ".blk-link-card a",
  ".blk-link-drawn button",
];

/** Gives the keyboard to what the one block with the caret shows of its link, if it shows any. */
function intoBlock(view: EditorView): boolean {
  const { from, to } = touchedRun(view.state);
  const block = to - from === 1 ? readBlocks(view.state.doc)[from] : undefined;
  const drawn = block && view.nodeDOM(block.pos);
  if (!(drawn instanceof HTMLElement) || !drawn.hasAttribute("data-shows")) return false;
  for (const first of FIRST) {
    const found = drawn.querySelector<HTMLElement>(first);
    if (found) {
      focusShown(found);
      return true;
    }
  }
  return false;
}

/**
 * Ctrl and Enter on a link that is shown as something else leads into what shows it, which the
 * Tab key never reaches from the text: there it arranges blocks. From then on the Tab key goes
 * through the block, into the frame of another site and out of it again, and Escape leads back to
 * the text.
 */
export const LinkKey = Extension.create({
  name: "linkKey",
  priority: 960,
  addKeyboardShortcuts() {
    const { editor } = this;
    return { "Mod-Enter": () => intoBlock(editor.view) };
  },
});
