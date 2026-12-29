/** The shortcut that opens quick capture from anywhere. */
import { globalShortcut } from "electron";

import type { ShortcutState } from "../shared/picker.ts";

import { keysFor, stateAfter, type Desktop } from "./keys.ts";

/** Asks the system for the shortcut, and says what came of it. */
export function takeShortcut(desktop: Desktop, pressed: () => void): ShortcutState {
  try {
    return stateAfter(globalShortcut.register(keysFor(desktop.platform), pressed), desktop);
  } catch {
    return "taken";
  }
}
