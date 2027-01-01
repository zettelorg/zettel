import type { OwnSetup } from "./rows";
import type { ChangeView, ColumnWidth, GroupKey, NewView, PropertyId, View } from "./types";

/**
 * Changes of a view, in the words of a request. Each says what it is about and nothing else: whatever is left out stays as it
 * is, also what the person cannot see.
 */

/** How a view shows its columns. The last change of each of the three wins: nobody has typed anything there. */
export interface Look {
  order?: readonly PropertyId[];
  hidden?: readonly string[];
  widths?: readonly ColumnWidth[];
  folded?: readonly GroupKey[];
}

export const sayLook = ({
  order,
  hidden,
  widths,
  folded,
}: Look): Partial<Pick<View, "column_order" | "hidden" | "widths" | "folded">> => ({
  ...(order !== undefined && { column_order: [...order] }),
  ...(hidden !== undefined && { hidden: [...hidden] }),
  ...(widths !== undefined && { widths: [...widths] }),
  ...(folded !== undefined && { folded: [...folded] }),
});

/** What somebody has set for themselves, for everybody: only over the view that they have seen. */
export const saySetup = (own: OwnSetup, { version }: Pick<View, "version">): ChangeView => ({
  ...own,
  expected_version: version,
});

/** By what the rows are in groups, or by which date they are in a calendar. `null` for nothing. */
export const sayGroupBy = (property: PropertyId | null): ChangeView => ({
  group_by: property ?? "",
});
export const sayDateProperty = (property: PropertyId): ChangeView => ({ date_property: property });

/** What each layout cannot do without. */
export type NewLayout =
  | { layout: "table" }
  | { layout: "board"; group_by: PropertyId }
  | { layout: "calendar"; date_property: PropertyId };

export const sayLayout = (layout: NewLayout): ChangeView => ({ ...layout });

export const sayNewView = (name: string, layout: NewLayout): NewView => ({ name, ...layout });

/** A view of one's own setup beside the one that it was made on, with the same columns. */
export const sayCopy = (name: string, view: View, own: OwnSetup): NewView => ({
  name,
  after_view_id: view.id,
  layout: view.layout,
  ...(view.group_by !== null && { group_by: view.group_by }),
  ...(view.date_property !== null && { date_property: view.date_property }),
  column_order: view.column_order,
  hidden: view.hidden,
  widths: view.widths,
  fits: view.fits,
  filters: view.filters,
  filter_groups: view.filter_groups,
  sorts: view.sorts,
  ...own,
});
