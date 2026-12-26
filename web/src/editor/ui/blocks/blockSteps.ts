import { Extension } from "@tiptap/core";

import { ARRANGING_KEYS } from "../../flat/keymap";
import { runAsStep, type StepName } from "../steps";

type Key = keyof typeof ARRANGING_KEYS;

/** What each of the keys is called as a step. A key without a name here does not compile. */
const NAMES = {
  Tab: "indent",
  "Shift-Tab": "outdent",
  "Mod-Shift-ArrowUp": "moveUp",
  "Mod-Shift-ArrowDown": "moveDown",
} as const satisfies Record<Key, StepName>;

/**
 * The keys that arrange blocks, each as a step of its own for undo, and none of them on a page that
 * may only be read. Pressed right after typing, a Tab would otherwise be undone with the words.
 */
export const BlockSteps = Extension.create({
  name: "blockSteps",
  priority: 952,
  addKeyboardShortcuts() {
    const { editor } = this;
    const bind = (key: Key) => () => runAsStep(editor, NAMES[key], ARRANGING_KEYS[key]);
    const keys: Record<Key, () => boolean> = {
      Tab: bind("Tab"),
      "Shift-Tab": bind("Shift-Tab"),
      "Mod-Shift-ArrowUp": bind("Mod-Shift-ArrowUp"),
      "Mod-Shift-ArrowDown": bind("Mod-Shift-ArrowDown"),
    };
    return keys;
  },
});
