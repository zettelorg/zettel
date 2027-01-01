import { useEffect, useEffectEvent, type KeyboardEvent } from "react";

import { errorMessage } from "@/api/errors";
import type { GroupKey, PageId, PropertyValue } from "@/api/types";
import { isTicked } from "@/api/values";
import { TITLE, valueText } from "@/features/properties";
import { atLeastLevel } from "@/features/sharing";
import { showToast } from "@/ui";

import { useShown } from "../context";
import type { TableContext } from "./context";
import { type Cell, HEADER, only } from "./cursor";
import { gridAction, type GridAction } from "./keys";
import { type Line, newKey, rowKey } from "./lines";
import type { GridState } from "./use-grid";
import type { TableLines } from "./use-lines";
import type { usePaste } from "./use-paste";

interface Around {
  table: TableLines;
  grid: GridState;
  paste: ReturnType<typeof usePaste>;
  /** The line with the keyboard. */
  active: Line | undefined;
}

/** Keys that are pressed in a menu or an editor of the table come by here as well, and are not meant. */
const isOnCell = (target: EventTarget) =>
  target instanceof HTMLElement && target.closest("[data-active]") === target;

/** The menu of a row hangs from a button in its first cell. */
const openMenu = (cell: Element | null) =>
  cell?.closest('[role="row"]')?.querySelector<HTMLElement>("[data-row-menu]")?.click();

type Bare = "clear" | "open" | "menu" | "undo" | "redo";

/** What the keys, the pointer and the clipboard do in a table. */
export function useTableActions({ table, grid, paste, active }: Around) {
  const shown = useShown();
  const { view, own, desk, sheet, rows, editable, isTouched, placeOf, say } = shown;
  const { lines, columns, fold } = table;
  const { cursor, editing, box } = grid;

  const tick = (line: Extract<Line, { is: "row" }>, column: Cell["column"]) => {
    const base = rows.valueOf(line.id, column);
    const next: PropertyValue = { kind: "checkbox", ticked: !isTicked(base) };
    void desk.writes.write({ page: line.id, column, kind: "checkbox", base, next });
  };
  /** Whether somebody may write in a line. A row can be closed to them although they may change its database. */
  const mayWrite = (line: Line | undefined): boolean => {
    if (!editable || line === undefined) return false;
    if (line.is === "row") return atLeastLevel(rows.rowOf(line.id)?.level ?? "view", "edit");
    return line.is === "new";
  };
  /** Opens the editor of a cell, or does what a press on it does where there is none. */
  const open = (cell: Cell, start: string | null) => {
    const line = lines.find(({ key }) => key === cell.line);
    if (line?.is === "group") fold(line.set);
    if (line === undefined || !mayWrite(line)) return;
    const column = columns.find(({ id }) => id === cell.column);
    if (line.is === "row" && column?.property?.kind === "checkbox") tick(line, column.id);
    // The line for a new row is one cell, whichever column somebody has come down from.
    else grid.edit(line.is === "new" ? { ...cell, column: TITLE } : cell, start);
  };
  const isByHand = (own.sorts ?? view.sorts).length === 0;
  /** Moves a row by one place, where the order is the one that people give by hand, and says where it is then. */
  const shiftRow = ({ id, set }: { id: PageId; set: GroupKey }, by: 1 | -1) => {
    if (!editable || !isByHand) return;
    // Another press can come before this one has been drawn.
    const now = sheet.view();
    const { ids = [], count = 0 } = now.sets.find(({ key }) => key === set) ?? {};
    const at = ids.indexOf(id);
    const after = ids[by === 1 ? at + 1 : at - 2];
    if (at < 0 || (by === 1 ? after === undefined : at === 0)) return;
    const spot = after === undefined ? "start" : { after };
    const title = valueText(now.valueOf(id, TITLE)) || "Untitled";
    say(`${title} is row ${at + by + 1} of ${count} now.`);
    desk
      .move(sheet, id, { set, to: null, from: null, spot, isOrdered: true })
      .catch((error: unknown) =>
        showToast({
          title: `“${title}” was not moved`,
          description: errorMessage(error),
          tone: "danger",
        }),
      );
  };

  const shiftActive = (by: 1 | -1) => {
    if (active?.is === "row") shiftRow(active, by);
  };

  /** Opens what the keyboard is on. The button in the header opens its menu by itself. */
  const press = (start: string | null): boolean => {
    if (cursor === null || cursor.at.line === HEADER) return false;
    open(cursor.at, start);
    return true;
  };
  const letGo = (): boolean => {
    if (cursor === null || cursor.at === cursor.to) return false;
    grid.go(only(cursor.at));
    return true;
  };
  /** The actions that say nothing more than their name. */
  const plain: Record<Bare, () => unknown> = {
    clear: () => editable && void paste.clear(),
    open: () => active?.is === "row" && shown.onOpen(active.id),
    menu: () => openMenu(document.activeElement),
    undo: shown.undo,
    redo: shown.redo,
  };
  /** `false`: nothing was done, and the browser does what it does with that key. */
  const act = (action: GridAction): boolean => {
    switch (action.do) {
      case "move":
      case "jump":
      case "page":
      case "next":
        // Behind the last cell of a row, Tab goes on to whatever comes after the table.
        return grid.move(action);
      case "edit":
        return press(action.start);
      case "press":
        return press(null);
      case "let_go":
        return letGo();
      case "shift_row":
        shiftActive(action.by);
        return true;
      case "clear":
      case "open":
      case "menu":
      case "undo":
      case "redo":
        plain[action.do]();
        return true;
    }
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (editing !== null || !isOnCell(event.target) || event.nativeEvent.isComposing) return;
    const action = gridAction(event);
    if (action === null || !act(action)) return;
    event.preventDefault();
    event.stopPropagation();
  };
  const onClip = (event: ClipboardEvent) => {
    const { activeElement: at } = document;
    const { clipboardData: data } = event;
    if (editing !== null || data === null || at === null || !isOnCell(at)) return;
    if (!(box.current?.contains(at) ?? false)) return;
    event.preventDefault();
    if (event.type === "paste") {
      if (editable) void paste.paste(data.getData("text/plain"));
      return;
    }
    const copied = paste.copy();
    if (copied === null) return;
    data.setData("text/plain", copied);
    if (event.type === "cut" && editable) void paste.clear();
  };
  // A cell is no field, so the browser sends these to wherever the last press has left a caret, and not to the cell.
  const clip = useEffectEvent(onClip);
  useEffect(() => {
    const stop = new AbortController();
    const hear = (event: ClipboardEvent) => clip(event);
    for (const type of ["copy", "cut", "paste"] as const) {
      document.addEventListener(type, hear, { signal: stop.signal });
    }
    return () => stop.abort();
  }, []);

  const onCell: TableContext["onCell"] = (cell, how) => {
    if (editing !== null) return;
    if (how.extends && cursor !== null) {
      grid.go({ at: cursor.at, to: cell });
      return;
    }
    grid.go(only(cell));
    const line = lines.find(({ key }) => key === cell.line);
    // A finger has no other way to a row, and whoever only reads has nothing to write in its name.
    const opens = cell.column === TITLE && (isTouched || !editable);
    if (line?.is === "row" && opens) shown.onOpen(line.id);
    else open(cell, null);
  };
  const onReach: TableContext["onReach"] = (cell) => {
    // The first cell has the keyboard before anybody has been in the table: from now on it is this one, wherever it goes.
    const isHere = cursor?.at.line === cell.line && cursor.at.column === cell.column;
    if (editing === null && !(grid.isUsed && isHere)) grid.go(only(cell));
  };
  const onNew: TableContext["onNew"] = (set, title, onward) => {
    const { id } = desk.add(sheet, placeOf(set), title);
    grid.done({ line: newKey(set), column: TITLE }, onward === "away" ? "away" : "stay");
    // The row goes on in its next cell. Otherwise the next one is typed.
    if (onward === "next") {
      grid.go(only({ line: rowKey(set, id), column: columns[1]?.id ?? TITLE }));
    }
  };
  const events = {
    // In the header the arrows go through the names, and do not open a menu.
    onKeyDownCapture: (event: KeyboardEvent) => {
      if (cursor?.at.line === HEADER) onKeyDown(event);
    },
    onKeyDown: (event: KeyboardEvent) => {
      if (cursor?.at.line !== HEADER) onKeyDown(event);
    },
  };
  return { events, onCell, onReach, onNew, onShift: isByHand ? shiftRow : null };
}
