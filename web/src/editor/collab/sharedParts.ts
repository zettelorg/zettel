import { TELLING } from "./beside";
import { OBJECT } from "./inlinePieces";
import type { Run } from "./runs";
import { partOf, type Span } from "./spans";

/** Text that two runs have in common, by where it is in each of them. */
interface Shared {
  from: Span[];
  to: Span[];
}

/** Where a text begins in one of the runs. */
interface Place {
  run: Run;
  at: number;
}

/** Every text of `TELLING` letters in the runs, with its places. */
function tellingIn(runs: readonly Run[]): Map<string, Place[]> {
  const places = new Map<string, Place[]>();
  for (const run of runs) {
    for (let at = 0; at + TELLING <= run.text.length; at++) {
      const part = run.text.slice(at, at + TELLING);
      const known = places.get(part);
      if (known) known.push({ run, at });
      else places.set(part, [{ run, at }]);
    }
  }
  return places;
}

/** A part of a run. */
function spansAt({ spans }: Run, at: number, len: number): Span[] {
  let start = 0;
  return spans.flatMap((span) => {
    const from = Math.max(at - start, 0);
    const to = Math.min(at + len - start, span.len);
    start += span.len;
    return to > from ? [partOf(span, from, to - from)] : [];
  });
}

/** Whether one text can be a copy of the other. */
type CanBe = (from: readonly Span[], to: readonly Span[]) => boolean;

/**
 * The parts that are in one of the old runs and in one of the new ones, and in no other that it can be from:
 * so many letters in a row are a text, and not chance. Each is as long as it can be.
 */
export function sharedParts(old: readonly Run[], now: readonly Run[], canBe: CanBe): Shared[] {
  if (now.length === 0) return [];
  // What is said in place of an inline node has no letters of its own.
  const isText = ({ text }: Run) => !text.startsWith(OBJECT);
  const before = tellingIn(old.filter(isText));
  const shared: Shared[] = [];
  for (const run of now.filter(isText)) {
    for (let at = 0; at + TELLING <= run.text.length; at++) {
      const places = before.get(run.text.slice(at, at + TELLING)) ?? [];
      const to = spansAt(run, at, TELLING);
      const [found, other] = places.filter((one) => canBe(spansAt(one.run, one.at, TELLING), to));
      if (!found || other) continue;
      let len = TELLING;
      const next = () => run.text[at + len];
      while (next() !== undefined && next() === found.run.text[found.at + len]) len++;
      shared.push({ from: spansAt(found.run, found.at, len), to: spansAt(run, at, len) });
      at += len - 1;
    }
  }
  return shared;
}
