import type { RowSpot } from "@/api/rows";
import type { PageId, PropertyId, PropertyValue, SaidValue } from "@/api/types";
import type { CellChange } from "@/api/values";

/** The title of a page stands among its values in a table, and is changed there as they are. */
export const TITLE = "title";
export type ColumnId = PropertyId | typeof TITLE;

/** What a row that is not made yet gets beside its name, and where it goes. */
export interface RowPlan {
  values: Record<string, SaidValue>;
  spot: RowSpot;
}

/** Which cell, and what the person saw there. */
export type CellAt = Omit<CellChange, "property" | "next"> & {
  page: PageId;
  column: ColumnId;
  /** The cell is the name of a row that has no page yet: it makes one. */
  row?: RowPlan;
};

/** A change of one cell: which one, what was seen there, and what the person made of it. */
export type Change = CellAt & Pick<CellChange, "next">;

/** Why a value is not stored. */
export type WhyNot =
  /** Somebody else has written another value since this one was begun. */
  | { is: "taken"; theirs: PropertyValue | null }
  | { is: "refused"; why: string }
  /** No answer came: it may be stored, or not. */
  | { is: "lost" }
  /** It was typed in a tab that was closed before it was stored. */
  | { is: "left" }
  /** It is no value of this property at all. */
  | { is: "wrong"; why: string };

/** A value that somebody has typed or chosen and the server does not have. */
export interface Unsaved {
  /** Which one it is: a cell can have several, when something was typed over a value that is not stored either. */
  key: string;
  change: Change;
  why: WhyNot;
}

export const cellOf = (page: PageId, column: ColumnId): string => `${page}:${column}`;
export const cellIn = ({ page, column }: CellAt): string => cellOf(page, column);
