import type {
  ColumnWidth,
  Database,
  GroupKey,
  Property,
  PropertyId,
  PropertyKind,
  View,
} from "@/api/types";
import { type ColumnId, TITLE } from "@/features/properties";

/** A column as a view shows it. The first one is always the name of the row, which is the title of its page. */
export type Column = { width: number } & (
  | { id: typeof TITLE; property: null }
  | { id: PropertyId; property: Property }
);

/** The bounds of the server. */
export const NARROWEST = 40;
export const WIDEST = 2000;

const TITLE_WIDTH = 280;
const widths: Record<PropertyKind, number> = {
  text: 220,
  number: 110,
  checkbox: 90,
  date: 150,
  select: 140,
  multi_select: 200,
  tags: 200,
  person: 170,
  relation: 200,
  url: 200,
};

type Shape = Pick<View, "column_order" | "hidden" | "widths">;

/** All columns of the database, in the order of the view: those that it names, and then the others. */
export function inOrder(
  { columns }: Pick<Database, "columns">,
  { column_order }: Shape,
): Property[] {
  const first = column_order.flatMap((id) => columns.find((column) => column.id === id) ?? []);
  return [...first, ...columns.filter((column) => !first.includes(column))];
}

const widthOf = (shape: Shape, id: ColumnId): number | undefined =>
  shape.widths.find(({ property, field }) => (id === TITLE ? field === "title" : property === id))
    ?.width;

export function shownColumns(database: Pick<Database, "columns">, shape: Shape): Column[] {
  const shown = inOrder(database, shape).filter(({ id }) => !shape.hidden.includes(id));
  return [
    { id: TITLE, property: null, width: widthOf(shape, TITLE) ?? TITLE_WIDTH },
    ...shown.map((property) => ({
      id: property.id,
      property,
      width: widthOf(shape, property.id) ?? widths[property.kind],
    })),
  ];
}

/** The widths of a view with another one for a column, or with the usual one. */
export function withWidth(shape: Shape, id: ColumnId, width: number | null): ColumnWidth[] {
  const isIt = ({ property, field }: ColumnWidth) =>
    id === TITLE ? field === "title" : property === id;
  const others = shape.widths.filter((one) => !isIt(one));
  if (width === null) return others;
  const fitting = Math.round(Math.min(WIDEST, Math.max(NARROWEST, width)));
  const which: Pick<ColumnWidth, "field" | "property"> =
    id === TITLE ? { field: "title" } : { property: id };
  return [...others, { ...which, width: fitting }];
}

/** What a view hides, with or without a column. */
export function withHidden({ hidden }: Shape, id: PropertyId, isHidden: boolean): string[] {
  const others = hidden.filter((one) => one !== id);
  return isHidden ? [...others, id] : others;
}

/** The groups that are folded, with or without one. */
export function withFolded(
  folded: readonly GroupKey[],
  set: GroupKey,
  isFolded: boolean,
): GroupKey[] {
  const others = folded.filter((one) => one !== set);
  return isFolded ? [...others, set] : others;
}

/** The order of all columns once one stands directly before another one, or last. */
export function movedColumn(
  order: readonly PropertyId[],
  id: PropertyId,
  before: PropertyId | null,
): PropertyId[] {
  if (id === before) return [...order];
  const rest = order.filter((one) => one !== id);
  const at = before === null ? -1 : rest.indexOf(before);
  return at < 0 ? [...rest, id] : [...rest.slice(0, at), id, ...rest.slice(at)];
}
