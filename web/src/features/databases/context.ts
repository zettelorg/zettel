import { createContext, use } from "react";

import type { OwnSetup } from "@/api/rows";
import type { Database, PageId, PageNode, PropertyId, View } from "@/api/types";

import type { Span } from "./calendar/span";
import type { Desk, NewRowPlace } from "./desk";
import type { Sheet, SheetView } from "./rows/sheet";
import type { Setup } from "./use-setup";

/** A view of a database as somebody looks at it, for every layout. */
export interface Shown {
  database: Database;
  node: PageNode;
  view: View;
  /** The view with all that was asked for it and is still on its way: for the settings themselves. */
  asked: View;
  /** What the person has set for themselves in the place of what the view says. */
  own: OwnSetup;
  setOwn: (own: OwnSetup | ((now: OwnSetup) => OwnSetup)) => void;
  /** The days that a calendar shows. */
  span: Span;
  setSpan: (span: Span) => void;
  desk: Desk;
  sheet: Sheet;
  rows: SheetView;
  setup: Setup;
  /** Whether the reader may change the database: its rows, its columns and its views. */
  editable: boolean;
  /** Whether the screen is touched, or as narrow as one: a row opens as a page there. */
  isTouched: boolean;
  onOpen: (row: PageId) => void;
  /** Opens the filters, with a new one for this column. */
  onFilter: (column: PropertyId | "title") => void;
  /** A new row: in this group, and as the filters want it. */
  placeOf: (set: string) => NewRowPlace;
  /** Tells a screen reader what was done. */
  say: (words: string) => void;
  /** Takes back what the person has done last, and does it once more. */
  undo: () => void;
  redo: () => void;
}

export const ShownDatabase = createContext<Shown | null>(null);

export function useShown(): Shown {
  const shown = use(ShownDatabase);
  if (shown === null) throw new Error("This is drawn in a database.");
  return shown;
}
