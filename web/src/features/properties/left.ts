import type { Property } from "@/api/types";

import { readValue } from "./read";
import { type Change, TITLE, type WhyNot } from "./writes";

/** A change that was typed and not stored before its page was closed, and why it is said now. */
export function leftIn(
  { columns }: { columns: readonly Property[] },
  at: Pick<Change, "page" | "column" | "base">,
  typed: string,
): [change: Change, why: Extract<WhyNot, { is: "left" | "wrong" }>] {
  const words = { kind: "text", text: typed } as const;
  if (at.column === TITLE) return [{ ...at, kind: "text", next: words }, { is: "left" }];
  const property = columns.find(({ id }) => id === at.column);
  const read = property === undefined ? null : readValue(typed, property, { people: [], tags: [] });
  const kind = property?.kind ?? "text";
  if (read?.is === "value") return [{ ...at, kind, next: read.value }, { is: "left" }];
  return [
    { ...at, kind, next: words },
    { is: "wrong", why: "The page was closed before it could be." },
  ];
}
