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

const KEYS: Record<string, Command> = {
  Enter: chainCommands(splitBlock, breakLineInCell),
  "Shift-Enter": breakLineInCell,
  Backspace: joinBackward,
  Delete: joinForward,
  Tab: outsideTables(indent),
  "Shift-Tab": outsideTables(outdent),
  "Mod-Shift-ArrowUp": moveUp,
  "Mod-Shift-ArrowDown": moveDown,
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
