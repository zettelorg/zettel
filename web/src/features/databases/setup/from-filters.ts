import { readDay, today } from "@/api/days";
import type {
  Database,
  NamedValue,
  Property,
  PropertyValue,
  RowTest,
  SaidValue,
  View,
} from "@/api/types";
import { sayValue } from "@/api/values";

import { aboutIn } from "./tests";

/** What one test wants of a row, if it leaves one value only. */
function wanted(property: Property, { is, value }: RowTest): PropertyValue | null {
  if (is === "exactly" && property.kind === "checkbox") {
    return { kind: "checkbox", ticked: value === true };
  }
  if (is === "exactly" && property.kind === "date") {
    const day = value === "today" ? today() : readDay(String(value));
    return day === null ? null : { kind: "date", day, last_day: null };
  }
  if (is !== "any_of" || property.kind !== "select") return null;
  const names = Array.isArray(value) ? value : [value];
  const option = property.options?.find(
    ({ id, name }) => names.includes(id) || names.includes(name),
  );
  return names.length === 1 && option !== undefined ? { kind: "select", option } : null;
}

/** The value that a row has in a group, as far as it can be shown before the server has said it. */
function inGroup(property: Property, value: SaidValue): PropertyValue | null {
  if (property.kind === "checkbox") return { kind: "checkbox", ticked: value === true };
  const option = property.options?.find(({ id }) => id === value);
  return option === undefined ? null : { kind: "select", option };
}

export interface FromStart {
  /** What is shown of it at once. */
  values: NamedValue[];
  said: Record<string, SaidValue>;
}

/**
 * What a new row has from the start, so that it is where somebody has made it: the value of its group, and what the filters
 * ask for where they leave no choice. If any one of several filters is enough, none of them says what the row has to be.
 */
export function fromStart(
  database: Pick<Database, "columns">,
  { filters, fits }: Pick<View, "filters" | "fits">,
  group: { property: Property; value: SaidValue } | null,
): FromStart {
  const start: FromStart = { values: [], said: {} };
  const give = ({ id, name }: Property, value: PropertyValue | null, said: SaidValue) => {
    if (id in start.said || said === "") return;
    start.said[id] = said;
    if (value !== null) start.values.push({ property_id: id, name, value });
  };
  if (group !== null) give(group.property, inGroup(group.property, group.value), group.value);
  if (fits === "any" && filters.length > 1) return start;
  for (const test of filters) {
    const property = aboutIn(database, test);
    const value = property == null ? null : wanted(property, test);
    if (property != null && value !== null) give(property, value, sayValue(value));
  }
  return start;
}
