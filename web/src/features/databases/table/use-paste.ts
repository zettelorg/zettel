import { useCallback } from "react";

import type { GroupKey, PageId, WorkspaceId } from "@/api/types";
import { type Change, type Known, plainText, TITLE } from "@/features/properties";
import { showToast } from "@/ui";

import type { Column } from "../columns";
import type { Desk, NewRow, NewRowPlace } from "../desk";
import type { Sheet, SheetView } from "../rows/sheet";
import { fromTable, layOut, type Pasted, toTable } from "./clip";
import { followed } from "./follow";
import type { Line } from "./lines";
import { PasteReader } from "./paste-reader";
import type { GridState } from "./use-grid";

/** The most rows that one paste makes. Each is a page of its own, and is made by itself. */
export const MOST_NEW_ROWS = 200;

interface Around {
  workspace: WorkspaceId;
  desk: Desk;
  sheet: Sheet;
  grid: GridState;
  lines: readonly Line[];
  /** The lines as they are at this moment, also in the middle of something that takes a while. */
  linesNow: () => readonly Line[];
  columns: readonly Column[];
  known: Known;
  placeOf: (set: GroupKey) => NewRowPlace;
}

const rowsIn = (lines: readonly Line[]) =>
  lines.flatMap((line) => (line.is === "row" ? [line] : []));

/** Reads the rows of these lines that are not here yet. Resolves with whether all of them are. */
async function readAll(sheet: Sheet, lines: readonly Line[]): Promise<boolean> {
  const last = new Map<GroupKey, number>();
  for (const line of lines) if (line.is === "missing") last.set(line.set, line.at);
  const read = await Promise.all([...last].map(([set, at]) => sheet.read(set, at)));
  return read.every(Boolean);
}

const sayUnread = (what: string) =>
  showToast({
    title: `Nothing was ${what}`,
    description: "Some of these rows could not be loaded. Try it again.",
    tone: "danger",
  });

const sayChanged = (what: string) =>
  showToast({
    title: `Nothing was ${what}`,
    description: "Somebody has changed which rows are here meanwhile. Mark them again.",
    tone: "danger",
  });

const rowsOf = (count: number) => (count === 1 ? "1 row" : `${count} rows`);

/** Says what did not go in, because nothing in the table shows it. */
function sayPasted(problems: readonly string[], left: number, more: () => void): void {
  if (problems.length === 0 && left === 0) return;
  const cells = problems.length === 1 ? "One cell was" : `${problems.length} cells were`;
  const why = [...new Set(problems)].slice(0, 3);
  showToast({
    title: problems.length === 0 ? `${rowsOf(left)} to go` : `${cells} not pasted`,
    description: [
      ...why,
      ...(left > 0 ? [`At most ${MOST_NEW_ROWS} new rows are made at once.`] : []),
    ].join(" "),
    tone: problems.length === 0 ? "neutral" : "danger",
    timeout: 0,
    ...(left > 0 && {
      action: { label: `Paste the next ${Math.min(left, MOST_NEW_ROWS)}`, onClick: more },
    }),
  });
}

/** Cells that go to the clipboard, and come from it: from this table, or from any spreadsheet. */
export function usePaste(around: Around) {
  const { desk, sheet, grid, lines, linesNow, columns } = around;
  const { range } = grid;
  const [first, last] = range?.lines ?? [0, -1];
  const from = Math.max(0, first);
  const [left, right] = range?.columns ?? [0, -1];

  const changeOf = useCallback(
    (before: SheetView, id: PageId, column: Column, next: Change["next"]): Change => {
      // Meanwhile somebody can have changed what was here. It is replaced only if the person has seen it.
      const { valueOf } = before.rowOf(id) === undefined ? sheet.view() : before;
      const kind = column.property?.kind ?? "text";
      return { page: id, column: column.id, kind, base: valueOf(id, column.id), next };
    },
    [sheet],
  );

  /** What is marked, as a spreadsheet takes it, or `null` if some of it has not been read. */
  const copy = (): string | null => {
    const marked = lines.slice(from, last + 1);
    if (marked.some(({ is }) => is === "missing")) {
      void readAll(sheet, marked);
      showToast({
        title: "Nothing was copied yet",
        description: "Some of these rows are still being loaded. Copy them again in a moment.",
      });
      return null;
    }
    const { valueOf } = sheet.view();
    const which = columns.slice(left, right + 1);
    return toTable(
      rowsIn(marked).map(({ id }) => which.map((column) => plainText(valueOf(id, column.id)))),
    );
  };

  const clear = async () => {
    const before = sheet.view();
    if (!(await readAll(sheet, lines.slice(from, last + 1)))) {
      sayUnread("emptied");
      return;
    }
    const marked = followed(lines, linesNow(), from, last - from + 1);
    if (marked === null) {
      sayChanged("emptied");
      return;
    }
    const which = columns.slice(left, right + 1);
    await desk.changeMany(
      rowsIn(marked).flatMap(({ id }) =>
        which
          .map((column) => changeOf(before, id, column, null))
          // A row keeps its name: without one nobody would find it again.
          .filter(({ column, base }) => column !== TITLE && base !== null),
      ),
    );
  };

  /** Writes cells and makes rows of what goes beyond the last one, in their order. Where there are too many it offers to go on. */
  const put = async (
    before: SheetView,
    set: GroupKey,
    { cells, more }: Pasted<{ id: PageId }, Column>,
  ): Promise<void> => {
    const reader = new PasteReader(around.workspace, around.known);
    const changes: Change[] = [];
    for (const { line, column, text } of cells) {
      const value = await reader.value(column, text);
      if (value !== undefined) changes.push(changeOf(before, line.id, column, value));
    }
    const added: NewRow[] = [];
    for (const row of more.slice(0, MOST_NEW_ROWS)) {
      const made = await reader.newRow(around.placeOf(set), row);
      if (made !== null) added.push({ sheet, ...made });
    }
    const rest = more.slice(MOST_NEW_ROWS);
    sayPasted(reader.problems, rest.length, () => void put(before, set, { cells: [], more: rest }));
    await desk.changeMany(changes, added);
  };

  const paste = async (text: string) => {
    const before = sheet.view();
    const start = lines[from];
    // A picture has no text, and is nothing that goes into a cell.
    if (start === undefined || text === "") return;
    const rows = fromTable(text);
    const count = Math.max(rows.length, last - from + 1);
    const inSet = (all: readonly Line[]) =>
      all.filter((line) => line.set === start.set && line.is !== "group");
    const those = inSet(lines);
    const at = start.is === "group" ? 0 : those.indexOf(start);
    if (!(await readAll(sheet, those.slice(at, at + count)))) {
      sayUnread("pasted");
      return;
    }
    const now = followed(those, inSet(linesNow()), at, count);
    if (now === null) {
      sayChanged("pasted");
      return;
    }
    const isRow = start.is === "row" || start.is === "missing";
    const laid = layOut(rows, {
      lines: rowsIn(now),
      columns: isRow ? columns.slice(left) : columns,
      marked: {
        lines: rowsIn(now.slice(0, last - from + (start.is === "group" ? 0 : 1))).length,
        columns: isRow ? right - left + 1 : 1,
      },
    });
    await put(before, start.set, laid);
  };

  return { copy, clear, paste };
}
