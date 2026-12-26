import type { RowList, Step } from "./drop-target";
import { parentKey } from "./model";
import { canEdit, UNTITLED } from "./names";
import type { ItemRow, PageRow } from "./rows";

/**
 * What a key does in the tree, as the tree pattern of the ARIA practices describes it. Pure: the
 * component carries the intent out.
 */

/** The part of a key press that matters here. */
export interface Pressed {
  key: string;
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
}

export type KeyIntent =
  | { do: "focus"; key: string }
  | { do: "toggle"; key: string }
  | { do: "open"; row: PageRow }
  | { do: "rename"; row: PageRow }
  | { do: "step"; row: PageRow; step: Step };

/** How far Page Up and Page Down go. */
const PAGE = 10;

function itemAt(list: RowList, at: number): ItemRow | null {
  const row = list.rows[at];
  return row === undefined || row.kind === "label" ? null : row;
}

/** The row `by` rows on from `at`, or the last one before the list ends. Headings are passed over. */
function walk(list: RowList, at: number, by: number): KeyIntent | null {
  const step = Math.sign(by);
  let found: ItemRow | null = null;
  let left = Math.abs(by);
  for (let next = at + step; left > 0 && next >= 0 && next < list.rows.length; next += step) {
    const row = itemAt(list, next);
    if (row === null) continue;
    found = row;
    left -= 1;
  }
  return found === null ? null : { do: "focus", key: found.key };
}

function right(list: RowList, row: ItemRow, at: number): KeyIntent | null {
  if (row.twist === "closed") return { do: "toggle", key: row.key };
  return row.twist === "open" ? walk(list, at, 1) : null;
}

function left(row: ItemRow): KeyIntent | null {
  if (row.twist === "open") return { do: "toggle", key: row.key };
  return row.kind === "page" ? { do: "focus", key: parentKey(row.parent) } : null;
}

function activate(row: ItemRow): KeyIntent | null {
  if (row.kind === "page") return { do: "open", row };
  return row.twist === "none" ? null : { do: "toggle", key: row.key };
}

const steps: Partial<Record<string, Step>> = {
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowRight: "in",
  ArrowLeft: "out",
};

/** With Alt, the arrows move the page itself: the keyboard's way of dragging it. */
function moving(row: ItemRow, key: string): KeyIntent | null {
  const step = steps[key];
  return step === undefined || row.kind !== "page" ? null : { do: "step", row, step };
}

function plain(list: RowList, row: ItemRow, at: number, key: string): KeyIntent | null {
  switch (key) {
    case "ArrowDown":
      return walk(list, at, 1);
    case "ArrowUp":
      return walk(list, at, -1);
    case "PageDown":
      return walk(list, at, PAGE);
    case "PageUp":
      return walk(list, at, -PAGE);
    case "Home":
      return walk(list, -1, 1);
    case "End":
      return walk(list, list.rows.length, -1);
    case "ArrowRight":
      return right(list, row, at);
    case "ArrowLeft":
      return left(row);
    case "Enter":
    case " ":
      return activate(row);
    case "F2":
      return row.kind === "page" && canEdit[row.node.level] ? { do: "rename", row } : null;
    default:
      return null;
  }
}

/** What `pressed` does while focus is on the row `focused`. `null`: nothing, the key is not ours. */
export function keyIntent(list: RowList, focused: string, pressed: Pressed): KeyIntent | null {
  const at = list.index.get(focused);
  const row = at === undefined ? null : itemAt(list, at);
  if (at === undefined || row === null || pressed.ctrlKey || pressed.metaKey) return null;
  const intent = pressed.altKey ? moving(row, pressed.key) : plain(list, row, at, pressed.key);
  // A row that is focused already needs no move.
  return intent?.do === "focus" && intent.key === focused ? null : intent;
}

/**
 * How many rows typing a letter looks at. Without a limit one key press would cost more the more
 * pages are open; with it, a row further away than this is not found by typing.
 */
export const TYPE_AHEAD_REACH = 2000;

const nameOf = (row: ItemRow) => (row.kind === "group" ? row.name : row.node.title || UNTITLED);

/**
 * The next row whose name starts with `text`, from the row after `focused` on and around the end.
 * With more than one letter the focused row itself may be the one.
 */
export function typeAhead(list: RowList, focused: string, text: string): string | null {
  const wanted = text.toLocaleLowerCase();
  const count = list.rows.length;
  const start = (list.index.get(focused) ?? -1) + (text.length > 1 ? 0 : 1);
  for (let step = 0; step < Math.min(count, TYPE_AHEAD_REACH); step += 1) {
    const row = itemAt(list, (start + step + count) % count);
    if (row?.kind === "group" || row?.kind === "page") {
      if (nameOf(row).toLocaleLowerCase().startsWith(wanted)) return row.key;
    }
  }
  return null;
}
