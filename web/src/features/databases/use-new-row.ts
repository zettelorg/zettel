import { today } from "@/api/days";
import type { Day, Property, PropertyValue } from "@/api/types";
import { sayValue } from "@/api/values";

import { useShown } from "./context";
import type { NewRowPlace } from "./desk";
import { ALL } from "./rows/model";

/** What a new row has from the start that is made on a day of a calendar. */
export function onDay(
  place: NewRowPlace,
  column: Pick<Property, "id" | "name">,
  day: Day,
): NewRowPlace {
  const value: PropertyValue = { kind: "date", day, last_day: null };
  return {
    ...place,
    values: [...place.values, { property_id: column.id, name: column.name, value }],
    said: { ...place.said, [column.id]: sayValue(value) },
  };
}

/** Makes a row where the person looks first: at the top of the table, in the first group, or today. It has no name yet, and is opened to get one. */
export function useNewRow(): () => void {
  const { database, view, desk, sheet, rows, placeOf, onOpen } = useShown();
  return () => {
    const place = { ...placeOf(rows.sets[0]?.key ?? ALL), spot: "start" } as const;
    const date = database.columns.find(({ id }) => id === view.date_property);
    const isDay = view.layout === "calendar" && date !== undefined;
    const { made } = desk.add(sheet, isDay ? onDay(place, date, today()) : place, "");
    void made.then((page) => page !== null && onOpen(page));
  };
}
