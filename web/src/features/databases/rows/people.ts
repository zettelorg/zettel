import type { Database, Person } from "@/api/types";

import type { SheetView } from "./sheet";

const nobody: readonly Person[] = [];

/** Everybody who is named in the rows that are here: a guest is told of nobody else. */
export function peopleIn(
  { columns }: Pick<Database, "columns">,
  { sets, rowOf }: Pick<SheetView, "sets" | "rowOf">,
): readonly Person[] {
  if (!columns.some(({ kind }) => kind === "person")) return nobody;
  const ids = sets.flatMap((set) => set.ids);
  return ids.flatMap((id) =>
    (rowOf(id)?.values ?? []).flatMap(({ value }) =>
      value?.kind === "person" ? value.people : [],
    ),
  );
}
