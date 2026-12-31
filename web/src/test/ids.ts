import { parseId, parseText, timestamp, type WireIds } from "../api/boundary";
import type { BlockId, Timestamp, WorkspaceSlug } from "../api/types";

/** An id for a test: `testId("PageId", 3)` is the same page every time, and no other number's. */
export function testId<Brand extends keyof WireIds>(brand: Brand, n: number): WireIds[Brand] {
  const id = parseId(brand, `01900000-0000-7000-8000-${n.toString(16).padStart(12, "0")}`);
  if (id === null) throw new Error(`no ${brand} for ${n}`);
  return id;
}

/** The address of a workspace for a test, as it comes in a response: `testSlug("family")`. */
export function testSlug(text: string): WorkspaceSlug {
  const slug = parseText("WorkspaceSlug", text);
  if (slug === null) throw new Error(`"${text}" is no workspace address`);
  return slug;
}

/** The id of a block or of a mention for a test, as a text has it: `testBlockId("m-1")`. */
export function testBlockId(text: string): BlockId {
  const id = parseText("BlockId", text);
  if (id === null) throw new Error(`"${text}" is no id of a block`);
  return id;
}

/** A time for a test, as it comes in a response: `testTime("2026-12-25T15:00:00Z")`. */
export function testTime(text: string): Timestamp {
  return timestamp(new Date(text));
}

const day = 24 * 60 * 60 * 1000;

/** A time so many days from now, for what a screen compares with the clock: `daysFromNow(-3)`. */
export function daysFromNow(days: number): Timestamp {
  return timestamp(new Date(Date.now() + days * day));
}
