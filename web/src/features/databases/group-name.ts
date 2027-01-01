import type { Property, RowsGroup } from "@/api/types";

/** What a group is called, wherever somebody reads or hears of it: an option, a person, a box with or without a tick, or nothing. */
export function nameOfGroup(
  { group, name }: Pick<RowsGroup, "group" | "name">,
  property: Pick<Property, "name" | "kind"> | undefined,
): string {
  const about = property?.name ?? "value";
  if (group === "none") return `No ${about}`;
  if (property?.kind === "checkbox") return group === "true" ? about : `Not ${about}`;
  return name ?? "";
}
