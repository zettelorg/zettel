/** What a key does in a table while no cell is being written in. */
export type GridAction =
  | { do: "move"; lines: number; columns: number; extends: boolean }
  /** To the first or the last cell of the row, or of the whole table. */
  | {
      do: "jump";
      to: "row_start" | "row_end" | "start" | "end" | "top" | "bottom";
      extends: boolean;
    }
  | { do: "page"; by: 1 | -1; extends: boolean }
  /** To the next cell of the row, or out of the table behind its last one. */
  | { do: "next"; by: 1 | -1 }
  /** Opens the editor of the cell, with this in it in the place of what is there. */
  | { do: "edit"; start: string | null }
  /** What Enter does: writes in a cell, ticks a checkbox, folds a group, opens the menu of a column. */
  | { do: "press" }
  | { do: "clear" }
  | { do: "open" }
  /** Opens the menu of the row. */
  | { do: "menu" }
  | { do: "shift_row"; by: 1 | -1 }
  | { do: "undo" }
  | { do: "redo" }
  /** Lets go of a range. */
  | { do: "let_go" };

export interface Pressed {
  key: string;
  shiftKey: boolean;
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
}

const arrows: Partial<Record<string, readonly [lines: number, columns: number]>> = {
  ArrowUp: [-1, 0],
  ArrowDown: [1, 0],
  ArrowLeft: [0, -1],
  ArrowRight: [0, 1],
};

const edges: Partial<Record<string, Extract<GridAction, { do: "jump" }>["to"]>> = {
  ArrowUp: "top",
  ArrowDown: "bottom",
  ArrowLeft: "row_start",
  ArrowRight: "row_end",
};

function arrow(pressed: Pressed, isMod: boolean): GridAction | null {
  const { key, shiftKey, altKey } = pressed;
  const [lines, columns] = arrows[key] ?? [0, 0];
  if (lines === 0 && columns === 0) return null;
  if (altKey) return lines === 0 ? null : { do: "shift_row", by: lines > 0 ? 1 : -1 };
  const to = edges[key];
  if (isMod && to !== undefined) return { do: "jump", to, extends: shiftKey };
  return { do: "move", lines, columns, extends: shiftKey };
}

function command({ key, shiftKey }: Pressed): GridAction | null {
  switch (key.toLowerCase()) {
    case "z":
      return { do: shiftKey ? "redo" : "undo" };
    case "y":
      return { do: "redo" };
    case "enter":
      return { do: "open" };
    case "home":
      return { do: "jump", to: "start", extends: shiftKey };
    case "end":
      return { do: "jump", to: "end", extends: shiftKey };
    default:
      return null;
  }
}

const plain: Partial<Record<string, (shift: boolean) => GridAction | null>> = {
  Home: (shift) => ({ do: "jump", to: "row_start", extends: shift }),
  End: (shift) => ({ do: "jump", to: "row_end", extends: shift }),
  PageUp: (shift) => ({ do: "page", by: -1, extends: shift }),
  PageDown: (shift) => ({ do: "page", by: 1, extends: shift }),
  Tab: (shift) => ({ do: "next", by: shift ? -1 : 1 }),
  Enter: () => ({ do: "press" }),
  " ": () => ({ do: "press" }),
  F2: () => ({ do: "edit", start: null }),
  Delete: () => ({ do: "clear" }),
  Backspace: () => ({ do: "clear" }),
  Escape: () => ({ do: "let_go" }),
  ContextMenu: () => ({ do: "menu" }),
  F10: (shift) => (shift ? { do: "menu" } : null),
};

/** The action of a key, or `null` for one that the browser keeps, such as the one that copies. */
export function gridAction(pressed: Pressed): GridAction | null {
  const isMod = pressed.ctrlKey || pressed.metaKey;
  const moved = arrow(pressed, isMod);
  if (moved !== null) return moved;
  // AltGr writes a letter, and a browser says of it that Ctrl and Alt are held.
  const isLetter = Array.from(pressed.key).length === 1 && pressed.key !== " ";
  if (isLetter && (!isMod || (pressed.ctrlKey && pressed.altKey)) && !pressed.metaKey) {
    return pressed.altKey && !pressed.ctrlKey ? null : { do: "edit", start: pressed.key };
  }
  if (isMod) return command(pressed);
  return pressed.altKey ? null : (plain[pressed.key]?.(pressed.shiftKey) ?? null);
}
