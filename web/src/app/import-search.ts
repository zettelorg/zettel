import { parseId } from "@/api/boundary";
import type { ImportId } from "@/api/types";

/**
 * All that the import screen reads from its address: the import to show. Anything that is no id
 * is dropped, and the screen shows what it would show without one.
 */
export function importSearch(search: Record<string, unknown>): { import?: ImportId } {
  const raw = search["import"];
  const id = typeof raw === "string" ? parseId("ImportId", raw) : null;
  return id === null ? {} : { import: id };
}
