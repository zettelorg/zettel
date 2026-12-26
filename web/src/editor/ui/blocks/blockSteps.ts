import { Extension } from "@tiptap/core";
import type { Command } from "@tiptap/pm/state";

import { moveDown, moveUp } from "../../flat/moving";
import { indent, outdent } from "../../flat/nesting";
import { runAsStep } from "../steps";

/** Inside a table the key belongs to the table: Tab goes to the next cell. */
const outsideTables =
  (command: Command): Command =>
  (state, dispatch, view) =>
    state.selection.$from.depth <= 1 && command(state, dispatch, view);

const KEYS: Record<string, Command> = {
  Tab: outsideTables(indent),
  "Shift-Tab": outsideTables(outdent),
  "Mod-Shift-ArrowUp": moveUp,
  "Mod-Shift-ArrowDown": moveDown,
};

/**
 * The keys that arrange blocks, each as a step of its own for undo, and none of them on a page that
 * may only be read. Pressed right after typing, a Tab would otherwise be undone with the words.
 */
export const BlockSteps = Extension.create({
  name: "blockSteps",
  priority: 952,
  addKeyboardShortcuts() {
    const { editor } = this;
    return Object.fromEntries(
      Object.entries(KEYS).map(([name, command]) => [name, () => runAsStep(editor, command)]),
    );
  },
});
