import { createContext, use } from "react";

import type { GroupKey, PageId, Person, Property } from "@/api/types";
import type { Onward } from "@/features/properties";

import type { Column } from "../columns";
import type { Desk, NewRowPlace } from "../desk";
import type { Sheet, SheetView } from "../rows/sheet";
import type { RowMoves } from "../row-menu";
import type { Cell } from "./cursor";
import type { RowDrag } from "./use-row-drag";

/** What a line of the table needs of the table around it. */
export interface TableContext {
  desk: Desk;
  sheet: Sheet;
  view: SheetView;
  columns: readonly Column[];
  /** By what the rows are in groups. */
  groupedBy: Property | undefined;
  editable: boolean;
  /** People whom a guest has seen: those who are named in the rows. */
  seen: readonly Person[];
  /** Whether the screen is touched: a press on a name then opens its page. */
  isTouched: boolean;
  onOpen: (id: PageId) => void;
  /** The focus has come to a cell in another way than by the arrows: with a screen reader, or a press. */
  onReach: (cell: Cell) => void;
  /** Somebody has pressed a cell. */
  onCell: (cell: Cell, how: { extends: boolean }) => void;
  /** The editor of a cell is done. */
  onDone: (cell: Cell, onward: Onward) => void;
  /** A new row: in this group, and as the filters want it. */
  placeOf: (set: GroupKey) => NewRowPlace;
  onNew: (set: GroupKey, title: string, onward: Onward) => void;
  onFold: (set: GroupKey) => void;
  /** The rows that are marked, if there are several. */
  marked: readonly PageId[];
  /** What the menu of a row has for moving it. */
  movesOf: (row: { id: PageId; set: GroupKey }) => RowMoves;
  drag: RowDrag;
  /** Gives the keyboard back to the cell that it was in. */
  onBack: () => void;
}

export const Table = createContext<TableContext | null>(null);

export function useTable(): TableContext {
  const table = use(Table);
  if (table === null) throw new Error("A line of a table is drawn in a table.");
  return table;
}
