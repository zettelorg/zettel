import { holdsSeveral } from "./values";
import type {
  GroupKey,
  MoveRow,
  NewRow,
  PageId,
  Property,
  RowsGroup,
  SaidValue,
  View,
  ViewId,
  SearchRows,
} from "./types";
import { today } from "./days";

/**
 * What the screens of a database ask for, in the words of a request. Each body is made here and nowhere else.
 */

/** The filters and the order that somebody has set for themselves, in the place of those of the view. */
export type OwnSetup = Partial<Pick<View, "fits" | "filters" | "filter_groups" | "sorts">>;

/** The rows of a view, as somebody looks at them. The day is that of the person, for a filter that says "today". */
export const sayRowsOf = (view: ViewId, own: OwnSetup): SearchRows => ({
  view_id: view,
  today: today(),
  ...own,
});

/** Where a row goes among the others of its list. */
export type RowSpot = { to: "first" } | { to: "last" } | { to: "after"; row: PageId };

const saySpot = (spot: RowSpot): Pick<NewRow, "position" | "after_page_id"> =>
  spot.to === "after" ? { after_page_id: spot.row } : { position: spot.to };

/** A new row, with what it has from the start. */
export const sayNewRow = (
  title: string,
  values: Record<string, SaidValue>,
  spot: RowSpot,
): NewRow => ({
  title,
  ...(Object.keys(values).length > 0 && { values }),
  ...saySpot(spot),
});

/** One of the groups that rows are in, by the property that they are grouped by. */
export interface OfGroup {
  property: Property;
  group: RowsGroup;
}

/** The group of the rows that have no value. */
const NONE: GroupKey = "none";

/** What a row gets that goes from one group into another. Of several people, one goes and one comes, and the others stay. */
function sayGroup({ property, group: to }: OfGroup, from: RowsGroup): MoveRow {
  if (to.group === from.group) return {};
  if (!holdsSeveral[property.kind]) return { values: { [property.id]: to.value } };
  // Without anybody means that nobody is left, not that one of them goes.
  if (to.group === NONE) return { values: { [property.id]: "" } };
  return {
    add: { [property.id]: to.value },
    ...(from.group !== NONE && { remove: { [property.id]: from.value } }),
  };
}

/** A card that was dragged: into which group, and to which place there. `null` where the order is not made by hand. */
export const sayMove = (
  to: OfGroup | null,
  from: RowsGroup | null,
  spot: RowSpot | null,
): MoveRow => ({
  ...(to !== null && from !== null && sayGroup(to, from)),
  ...(spot !== null && saySpot(spot)),
});
