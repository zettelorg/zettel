import type {
  Database,
  GroupKey,
  NamedValue,
  Property,
  PropertyId,
  PropertyOption,
  PropertyValue,
  Row,
  View,
} from "@/api/types";
import { testId, testTime } from "@/test/ids";
import { aNode, inPage, whereIs } from "@/test/pages";

/** A database for tests: "Tasks", with its columns, its views and rows with values. */

export const tasks = aNode(40, { title: "Tasks", kind: "database" });

const option = (n: number, name: string, color: PropertyOption["color"]): PropertyOption => ({
  id: testId("OptionId", n),
  name,
  color,
});

export const todo = option(1, "To do", "grey");
export const doing = option(2, "Doing", "blue");
export const done = option(3, "Done", "green");

const column = (n: number, name: string, kind: Property["kind"], more: Partial<Property> = {}) => ({
  id: testId("PropertyId", n),
  name,
  kind,
  home: "database" as const,
  database_id: tasks.id,
  ...more,
});

export const status = column(1, "Status", "select", { options: [todo, doing, done] });
export const due = column(2, "Due", "date");
export const points = column(3, "Points", "number");
export const notes = column(4, "Notes", "text");
export const who = column(5, "Who", "person");
export const isPaid = column(6, "Paid", "checkbox");
export const columns: readonly Property[] = [status, due, points, notes, who, isPaid];

export function aView(n: number, changes: Partial<View> = {}): View {
  return {
    id: testId("ViewId", n),
    name: "Table",
    layout: "table",
    group_by: null,
    date_property: null,
    fits: "all",
    filters: [],
    filter_groups: [],
    sorts: [],
    column_order: [],
    hidden: [],
    widths: [],
    folded: [],
    version: testId("ViewVersion", n),
    in_part: false,
    ...changes,
  };
}

export function aDatabase(changes: Partial<Database> = {}): Database {
  return {
    ...tasks,
    ...whereIs(tasks),
    state: { state: "live" },
    created_by: null,
    created_at: testTime("2026-12-01T09:00:00Z"),
    columns: [...columns],
    views: [aView(1)],
    deleted: [],
    ...changes,
  };
}

export const inOption = (value: PropertyOption): PropertyValue => ({
  kind: "select",
  option: value,
});
export const amount = (number: number): PropertyValue => ({ kind: "number", number });
export const words = (text: string): PropertyValue => ({ kind: "text", text });

/** The values of a row, in the order of the columns and without those that are none. */
export function named(
  values: Readonly<Partial<Record<string, PropertyValue | null>>>,
): NamedValue[] {
  return columns.flatMap(({ id, name }) => {
    const value = values[id] ?? null;
    return value === null ? [] : [{ property_id: id, name, value }];
  });
}

export function aRow(
  n: number,
  values: Partial<Record<PropertyId, PropertyValue | null>> = {},
  changes: Partial<Row> & { group?: GroupKey } = {},
): Row {
  const id = testId("PageId", 100 + n);
  return {
    ...aNode(n, { id, title: `Row ${n}`, ...inPage(tasks.id) }),
    values: named(values),
    ...changes,
  };
}
