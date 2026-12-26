import { Extension } from "@tiptap/core";
import { chainCommands } from "@tiptap/pm/commands";
import type { Command } from "@tiptap/pm/state";

import { breakLineInCell } from "./cells";
import { moveDown, moveUp } from "./moving";
import { indent, outdent } from "./nesting";
import { flipToggleHere } from "./outlinePlugin";
import { joinBackward, joinForward, splitBlock } from "./text";

/** Inside a table the key belongs to the table: Tab goes to the next cell. */
const outsideTables =
  (command: Command): Command =>
  (state, dispatch, view) =>
    state.selection.$from.depth <= 1 && command(state, dispatch, view);

/**
 * The keys that arrange blocks. A page with menus around its blocks binds them again, to make each
 * of them a step of its own for undo, and takes them from here.
 */
export const ARRANGING_KEYS = {
  Tab: outsideTables(indent),
  "Shift-Tab": outsideTables(outdent),
  "Mod-Shift-ArrowUp": moveUp,
  "Mod-Shift-ArrowDown": moveDown,
} as const satisfies Record<string, Command>;

const KEYS: Record<string, Command> = {
  Enter: chainCommands(splitBlock, breakLineInCell),
  "Shift-Enter": breakLineInCell,
  Backspace: joinBackward,
  Delete: joinForward,
  ...ARRANGING_KEYS,
  "Mod-Enter": chainCommands(flipToggleHere, breakLineInCell),
};

export const BlockKeys = Extension.create({
  name: "blockKeys",
  priority: 950,
  addKeyboardShortcuts() {
    const { editor } = this;
    return Object.fromEntries(
      Object.entries(KEYS).map(([key, command]) => [
        key,
        () => command(editor.state, (tr) => editor.view.dispatch(tr), editor.view),
      ]),
    );
  },
});
