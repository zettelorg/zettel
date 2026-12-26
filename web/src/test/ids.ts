import { parseId, type WireIds } from "../api/boundary";

/** An id for a test: `testId("PageId", 3)` is the same page every time, and no other number's. */
export function testId<Brand extends keyof WireIds>(brand: Brand, n: number): WireIds[Brand] {
  const id = parseId(brand, `01900000-0000-7000-8000-${n.toString(16).padStart(12, "0")}`);
  if (id === null) throw new Error(`no ${brand} for ${n}`);
  return id;
}
