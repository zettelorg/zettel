import type { RowList } from "./drop-target";
import type { Tree } from "./model";
import { canEdit } from "./names";
import type { PageRow, Row } from "./rows";
import { keyIntent, type Pressed } from "./tree-keys";

/**
 * The pages of the tree that are selected, to do one thing with all of them: which they are after
 * a click or a key, and which of them are meant then. Pure: the components carry it out.
 */

export interface Selection {
  /** The keys of the rows. One that is out of sight, below a closed page, does not count. */
  keys: ReadonlySet<string>;
  /** Where a range starts: the row that was picked last by itself. */
  anchor: string | null;
}

export const nothing: Selection = { keys: new Set(), anchor: null };

/** How a row is picked: alone, beside the others, or with every row from the start of a range. */
export type Pick = "toggle" | "range";

/** What the person may not change, nothing here can be done with: it is no part of a selection. */
export const isSelectable = (row: Row): boolean => selectable([row]).length > 0;

const selectable = (rows: readonly Row[]): PageRow[] =>
  rows.flatMap((row) => (row.kind === "page" && canEdit[row.node.level] ? [row] : []));

/** The selection with the row `key` in it, or without it if it was. */
export function toggled({ keys }: Selection, key: string): Selection {
  const next = new Set(keys);
  if (!next.delete(key)) next.add(key);
  return { keys: next, anchor: key };
}

/** The selection without these rows. */
export const without = ({ keys, anchor }: Selection, gone: ReadonlySet<string>): Selection => ({
  keys: new Set([...keys].filter((key) => !gone.has(key))),
  anchor: anchor !== null && gone.has(anchor) ? null : anchor,
});

/**
 * Where a range begins. While something is selected it goes on from where that began, unless a key was
 * pressed on a row that could be selected and is not: then it begins there. `focused` is the row that a key was
 * pressed on, or `null` for a click, which begins a new range at the row `current`.
 */
export function rangeStart(
  list: RowList,
  { keys, anchor }: Selection,
  focused: string | null,
  current: string | null,
): string | null {
  const at = focused === null ? undefined : list.rows[list.index.get(focused) ?? -1];
  const isGoingOn = keys.size > 0 && (at === undefined || keys.has(at.key) || !isSelectable(at));
  return isGoingOn ? anchor : (focused ?? current);
}

/** The pages from the row `from` to the row `to`, whichever comes first. */
export function ranged(list: RowList, from: string, to: string): Selection {
  const end = list.index.get(to);
  if (end === undefined) return nothing;
  const start = list.index.get(from) ?? end;
  const rows = list.rows.slice(Math.min(start, end), Math.max(start, end) + 1);
  const keys = new Set(selectable(rows).map(({ key }) => key));
  return { keys, anchor: start === end ? to : from };
}

/** The selected rows that can be seen, from the top down. */
export const selectedRows = (list: RowList, { keys }: Selection): PageRow[] =>
  keys.size === 0 ? [] : selectable(list.rows).filter(({ key }) => keys.has(key));

/** `rows` without those below another one of them: they go along with it, wherever it goes. */
export function topmost(tree: Tree, rows: readonly PageRow[]): PageRow[] {
  const ids = new Set(rows.map(({ node }) => node.id));
  return rows.filter(({ node }) => !tree.ancestors(node.id).some(({ id }) => ids.has(id)));
}

export type SelectIntent = { do: "clear" } | { do: Pick; key: string };

/**
 * What a key does to the selection while focus is on the row `focused`: with Shift, whatever moves
 * focus selects up to where it goes, Ctrl and the space bar pick the row itself, and Escape lets
 * go of everything. `null`: the key is about something else.
 */
export function selectIntent(
  list: RowList,
  focused: string,
  pressed: Pressed & { shiftKey: boolean },
): SelectIntent | null {
  const { key, altKey, ctrlKey, metaKey, shiftKey } = pressed;
  if (altKey) return null;
  if (key === " " && (ctrlKey || metaKey)) return { do: "toggle", key: focused };
  if (ctrlKey || metaKey) return null;
  if (key === "Escape") return { do: "clear" };
  // Left and right open and close rows, with Shift too.
  if (!shiftKey || key === "ArrowLeft" || key === "ArrowRight") return null;
  const intent = keyIntent(list, focused, pressed);
  return intent?.do === "focus" ? { do: "range", key: intent.key } : null;
}

/** How a click picks its row, or `null` for a click that opens the page. */
export function clickPick(
  event: Record<"altKey" | "ctrlKey" | "metaKey" | "shiftKey", boolean>,
): Pick | null {
  if (event.altKey) return null;
  if (event.shiftKey) return "range";
  return event.ctrlKey || event.metaKey ? "toggle" : null;
}
