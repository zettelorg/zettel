import { useEffect, useMemo, useRef, useState } from "react";

import { useWorkspace } from "@/app/session";
import { TITLE, useKnown } from "@/features/properties";
import { useMediaQuery } from "@/lib/useMediaQuery";

import { Button } from "@/ui";

import { useShown } from "../context";
import { useKeptFocus } from "../use-kept-focus";
import { useIsFiltered } from "../no-rows";
import { usePut } from "../use-put";
import { ALL } from "../rows/model";
import { Table, type TableContext } from "./context";
import { only } from "./cursor";
import { type Line, rowKey } from "./lines";
import { HeaderRow } from "./header-row";
import { LineOf, type LineState } from "./row-lines";
import { useColumnEvents } from "./use-column-events";
import { type GridState, useGrid } from "./use-grid";
import { type TableLines, useLines } from "./use-lines";
import { usePaste } from "./use-paste";
import { type Marked, useRowDrag } from "./use-row-drag";
import { useScrolling } from "./use-scrolling";
import { useTableActions } from "./use-table-actions";

/** As tall as `--db-row-h`, and taller where a finger has to meet it. */
const HEIGHT = 38;
const TOUCHED_HEIGHT = 44;
/** How many lines one press of Page Down goes on, or as many as there are in view. */
const PAGE = 15;
/** The room of the button behind the last column. */
const BEHIND = 40;

/** Whatever its values say by now, the row that the person is in stays where it is. */
function useHeldRow(line: Line | undefined, isInside: boolean, keep: TableLines["keep"]): void {
  const { sheet } = useShown();
  const row = isInside && line?.is === "row" ? line : null;
  const [id, set] = [row?.id ?? null, row?.set ?? ALL];
  useEffect(() => {
    sheet.hold(id, set);
    if (id !== null) keep(rowKey(set, id));
  }, [sheet, id, set, keep]);
  useEffect(() => () => sheet.hold(null, ALL), [sheet]);
}

type Where = Pick<GridState, "cursor" | "range" | "editing"> & Pick<TableLines, "columns">;

/** Where the person is, for the line at `index`. */
function stateOf(where: Where, isInside: boolean, index: number, key: string): LineState {
  const { cursor, range, editing, columns } = where;
  const isRange = isInside && cursor !== null && cursor.at !== cursor.to;
  const isMarked = isRange && range !== null && index >= range.lines[0] && index <= range.lines[1];
  const isAt = key === cursor?.at.line;
  return {
    active: isAt ? columns.findIndex(({ id }) => id === cursor.at.column) : null,
    marked: isMarked ? range.columns : null,
    editing:
      editing?.cell.line === key ? { column: editing.cell.column, start: editing.start } : null,
  };
}

/** The way to what does not fit in a text. Names of groups are lines too, so a table that is cut can have one row, or none. */
function OpenAll({ count, onAll }: { count: number; onAll: () => void }) {
  return (
    <Button size="sm" variant="ghost" className="mt-1" onClick={onAll}>
      {count > 1 ? `Open all ${count} rows` : "Open the whole table"}
    </Button>
  );
}

/**
 * A database as a table: a grid that is gone through with the arrows and written in where it stands. Only the rows near the
 * eye are drawn, and they are read part by part as somebody scrolls.
 */
export function TableView() {
  const shown = useShown();
  const { database, view, desk, sheet, rows, editable, isTouched, placeOf, onOpen, inText } = shown;
  const { id: workspace } = useWorkspace();
  const height = useMediaQuery("(pointer: coarse)") ? TOUCHED_HEIGHT : HEIGHT;
  const table = useLines();
  const { lines, columns, seen } = table;
  const grid = useGrid(lines, columns, PAGE);
  const { box, cursor, range, editing } = grid;
  const at = cursor?.at ?? null;
  const { attach, scroller, totalHeight, drawn, activeLine, keepDrawn, onSent } = useScrolling({
    lines,
    columns,
    height,
    at,
    isUsed: grid.isUsed,
    rows: sheet.rows,
    isWhole: inText !== null,
  });
  const [isInside, setInside] = useState(false);
  useHeldRow(activeLine, isInside && grid.isUsed, table.keep);
  const isFiltered = useIsFiltered();
  const isEmpty = !isFiltered && rows.count === 0 && !lines.some(({ is }) => is === "row");
  const known = useKnown(seen);
  const { linesNow } = table;
  const paste = usePaste({
    workspace,
    desk,
    sheet,
    grid,
    lines,
    linesNow,
    columns,
    known,
    placeOf,
  });
  const marked = useMemo((): Marked => {
    const all = lines.slice(Math.max(0, range?.lines[0] ?? 0), (range?.lines[1] ?? -1) + 1);
    return {
      ids: all.flatMap((line) => (line.is === "row" ? [line.id] : [])),
      count: all.filter(({ is }) => is === "row" || is === "missing").length,
    };
  }, [lines, range?.lines]);
  const kept = useKeptFocus(box, (_, table_) =>
    editing === null ? table_.querySelector<HTMLElement>("[data-active]") : null,
  );
  const events = useColumnEvents(columns, grid.focus);
  const put = usePut();
  const actions = useTableActions({ table, grid, paste, active: activeLine, put, onSent });
  const pressed = useRef<Marked>({ ids: [], count: 0 });
  const drag = useRowDrag({
    lines,
    put,
    marked: () => pressed.current,
    scroller: () => scroller.current,
    onPut: (id, set) => {
      onSent(id);
      table.keep(rowKey(set, id));
      // The keyboard goes along. A folded group shows nothing of it.
      if (!table.folded.includes(set) || set === ALL) {
        grid.go(only({ line: rowKey(set, id), column: TITLE }));
      }
    },
  });
  // However far it is dragged, the row stays drawn: a browser gives up a drag whose row is gone.
  const taken = drag.dragged === null ? null : rowKey(drag.dragged.from, drag.dragged.id);
  useEffect(() => keepDrawn(taken), [keepDrawn, taken]);

  const context: TableContext = {
    desk,
    sheet,
    view: rows,
    columns,
    groupedBy: database.columns.find(({ id }) => id === view.group_by),
    editable,
    seen,
    isTouched,
    onOpen,
    onCell: actions.onCell,
    onReach: actions.onReach,
    onDone: grid.done,
    placeOf,
    onNew: actions.onNew,
    onFold: table.fold,
    marked: marked.ids,
    movesOf: actions.movesOf,
    drag,
    onBack: grid.focus,
  };
  const width = columns.reduce((sum, column) => sum + column.width, editable ? BEHIND : 0);
  return (
    <Table value={context}>
      <div ref={attach} className="db-table" data-few={inText !== null || undefined}>
        <div
          ref={box}
          role="grid"
          // The keyboard goes to one of its cells.
          tabIndex={-1}
          aria-label={database.title || "Untitled"}
          aria-rowcount={lines.length + 1}
          aria-colcount={columns.length + (editable ? 1 : 0)}
          aria-multiselectable="true"
          aria-readonly={!editable}
          {...actions.events}
          onPointerDownCapture={() => {
            pressed.current = marked;
          }}
          onFocus={(event) => {
            kept.onFocus(event);
            setInside(true);
          }}
          onBlur={(event) => {
            const { relatedTarget: to, currentTarget } = event;
            kept.onBlur(event);
            // An editor beside its cell is drawn elsewhere, and is still in it.
            if (!currentTarget.contains(to)) setInside(editing !== null);
          }}
          style={{ width, minWidth: "100%" }}
          className="relative outline-none"
        >
          <HeaderRow
            columns={columns}
            height={height}
            at={at}
            onReach={actions.onReach}
            events={events}
            pull={table.pull}
          />
          <div style={{ height: totalHeight }} className="relative">
            {drawn.map(({ index, top }) => {
              const line = lines[index];
              return line === undefined ? null : (
                <LineOf
                  key={line.key}
                  line={line}
                  isEmpty={isEmpty}
                  index={index}
                  style={{ top, height }}
                  state={stateOf({ cursor, range, editing, columns }, isInside, index, line.key)}
                />
              );
            })}
          </div>
        </div>
      </div>
      {inText !== null && table.isCut && <OpenAll count={rows.count} onAll={inText.onAll} />}
      {events.dialogs}
    </Table>
  );
}
