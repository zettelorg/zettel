import { Extension } from "@tiptap/core";
import type { Command } from "@tiptap/pm/state";

import { readBlocks, touchedRun } from "../../flat/model";
import { runAsStep } from "../steps";

/**
 * Ticks the to-dos the selection touches, or unticks them when all are ticked. An attribute of each
 * block, so what somebody types in one of them at that moment stays.
 */
export const tick: Command = (state, dispatch) => {
  const { from, to } = touchedRun(state);
  const todos = readBlocks(state.doc)
    .slice(from, to)
    .filter(({ node }) => node.type.name === "textBlock" && node.attrs["kind"] === "todo");
  if (todos.length === 0) return false;
  const checked = todos.every(({ node }) => node.attrs["checked"] === true) ? null : true;
  const { tr } = state;
  for (const { pos } of todos) tr.setNodeAttribute(pos, "checked", checked);
  dispatch?.(tr);
  return true;
};

/** Ctrl and Enter is the key for the box of a to-do, which the Tab key never reaches. */
export const TodoKey = Extension.create({
  name: "todoKey",
  priority: 955,
  addKeyboardShortcuts() {
    const { editor } = this;
    return { "Mod-Enter": () => runAsStep(editor, "tick", tick) };
  },
});
