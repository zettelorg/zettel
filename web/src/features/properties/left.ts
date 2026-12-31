import { type Change, TITLE, type WhyNot } from "./change";
import type { Held } from "./held";
import { readTitle, readValue } from "./read";

/** What a text means that was typed and not stored before its page was closed, and why it is said now. */
export function reread(
  kept: Change,
  typed: string,
): [change: Change, why: Extract<WhyNot, { is: "left" | "wrong" }>] {
  const words = { kind: "text", text: typed } as const;
  // Only what is written as text is typed, and none of it has a name that has to be known.
  const read =
    kept.column === TITLE
      ? readTitle(typed)
      : readValue(typed, { kind: kept.kind }, { people: [], tags: [] });
  if (read.is === "value") return [{ ...kept, next: read.value }, { is: "left" }];
  const why = read.is === "wrong" ? ` ${read.why}` : "";
  return [
    { ...kept, next: words },
    { is: "wrong", why: `Its field was closed before it could be.${why}` },
  ];
}

/** What stood in a field as the value that it means, once the field is gone. */
export function meant<Group>(held: Held<Group>, typed: string): Held<Group> {
  const [change, standing] = reread(held.change, typed);
  return { ...held, change, standing, typed: null };
}
