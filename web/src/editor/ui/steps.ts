import type { Editor } from "@tiptap/core";
import type { Command } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";

/**
 * Makes what `act` changes one step of the undo history. Without it, a change within half a second
 * of the last key would be undone together with what was typed before.
 */
export function asOneStep(editor: Editor, act: () => void): void {
  const history = yUndoPluginKey.getState(editor.state)?.undoManager;
  history?.stopCapturing();
  act();
  history?.stopCapturing();
}

/** Runs a command on the editor as it is now, as one step of the undo history. */
export function runAsStep(editor: Editor, command: Command): boolean {
  let applied = false;
  asOneStep(editor, () => {
    applied = command(editor.state, (tr) => editor.view.dispatch(tr), editor.view);
  });
  return applied;
}
