import { TELLING } from "./beside";
import { OBJECT } from "./inlinePieces";
import type { Run } from "./runs";
import { firstNot, partOf, type Span, SpanSet } from "./spans";

/** Text that two runs have in common, by where it is in each of them. */
interface Shared {
  from: Span[];
  to: Span[];
}

/** A text whose letters can be looked up by where they stand in it. */
class Text {
  readonly text: string;
  private readonly spans: readonly Span[];
  /** Where each of the spans begins. */
  private readonly starts: number[] = [];

  constructor(text: string, spans: readonly Span[]) {
    this.text = text;
    this.spans = spans;
    let start = 0;
    for (const { len } of spans) {
      this.starts.push(start);
      start += len;
    }
  }

  /** The first span that is not wholly in front of a place. */
  private indexAt(at: number): number {
    return firstNot(this.starts, (start) => start <= at) - 1;
  }

  /** The letter that was written first. */
  get first(): Span | null {
    const [first, ...others] = this.spans;
    return first
      ? others.reduce((one, other) => (other.clock < one.clock ? other : one), first)
      : null;
  }

  letterAt(at: number): Span | null {
    const index = this.indexAt(at);
    const [span, start] = [this.spans[index], this.starts[index]];
    return span && start !== undefined ? partOf(span, at - start, 1) : null;
  }

  spansAt(at: number, len: number): Span[] {
    const found: Span[] = [];
    for (let index = this.indexAt(at); index < this.spans.length; index++) {
      const [span, start] = [this.spans[index], this.starts[index]];
      if (!span || start === undefined || start >= at + len) break;
      const from = Math.max(at - start, 0);
      found.push(partOf(span, from, Math.min(at + len - start, span.len) - from));
    }
    return found;
  }
}

/** The parts of a run whose letters are among `parts`, which are in the order of the run. */
function cut(run: Run, parts: readonly Span[]): Text[] {
  const cuts: { from: number; to: number; spans: Span[] }[] = [];
  let [start, next] = [0, 0];
  for (const { client, clock, len } of run.spans) {
    for (let part = parts[next]; part; part = parts[++next]) {
      if (part.client !== client || part.clock < clock || part.clock >= clock + len) break;
      const from = start + part.clock - clock;
      const last = cuts.at(-1);
      if (last?.to === from) {
        last.to += part.len;
        last.spans.push(part);
      } else cuts.push({ from, to: from + part.len, spans: [part] });
    }
    start += len;
  }
  return cuts.map(({ from, to, spans }) => new Text(run.text.slice(from, to), spans));
}

/** Where a text begins in one of the runs. */
interface Place {
  text: Text;
  at: number;
}

/**
 * What stands in more places than this says nothing about where it is from, as the indents of code and
 * a row of dashes. Without an end to it the work would grow with the square of such a text.
 */
export const MOST_PLACES = 16;

/** Every text of `TELLING` letters, with its places: with one more than `MOST_PLACES` if there are so many. */
function tellingIn(texts: readonly Text[]): Map<string, Place[]> {
  const places = new Map<string, Place[]>();
  for (const text of texts) {
    for (let at = 0; at + TELLING <= text.text.length; at++) {
      const part = text.text.slice(at, at + TELLING);
      const known = places.get(part);
      if (!known) places.set(part, [{ text, at }]);
      else if (known.length <= MOST_PLACES) known.push({ text, at });
    }
  }
  return places;
}

/** What of a text can be looked for, or be what is found. */
type Eligible = (spans: readonly Span[]) => readonly Span[];

interface Among {
  /** The letters of the old runs that a new one can be a copy of, and those of the new ones that can be one. */
  free: Eligible;
  unknown: Eligible;
  /** Whether a letter can have been there before a text, by the letter of that which was written first. */
  isBefore: (from: Span, first: Span) => boolean;
}

/**
 * The parts that are in one of the old runs and in one of the new ones, and in no other that it can be from:
 * so many letters in a row are a text, and not chance. Each is as long as it can be, and each old letter is
 * found once. **The work grows with the length of the texts and no faster, whatever they say.**
 */
export function sharedParts(
  old: readonly Run[],
  now: readonly Run[],
  { free, unknown, isBefore }: Among,
): Shared[] {
  // What is said in place of an inline node has no letters of its own.
  const isText = ({ text }: Run) => text.length >= TELLING && !text.startsWith(OBJECT);
  const wanted = now.filter(isText).flatMap((run) => cut(run, unknown(run.spans)));
  if (!wanted.some(({ text }) => text.length >= TELLING)) return [];
  const before = tellingIn(old.filter(isText).flatMap((run) => cut(run, free(run.spans))));
  const used = new SpanSet([]);
  const isSource = ({ text, at }: Place, first: Span | null) => {
    const from = text.letterAt(at);
    return from !== null && first !== null && !used.has(from) && isBefore(from, first);
  };
  const shared: Shared[] = [];
  for (const one of wanted) {
    const { first } = one;
    for (let at = 0; at + TELLING <= one.text.length; at++) {
      const places = before.get(one.text.slice(at, at + TELLING));
      const found = onlyOne(places, (place) => isSource(place, first));
      if (!found) continue;
      const len = sameFrom(found, one, at);
      const from = found.text.spansAt(found.at, len);
      for (const span of from) used.add(span);
      shared.push({ from, to: one.spansAt(at, len) });
      at += len - 1;
    }
  }
  return shared;
}

/** The one place that a text can be from. `null` if there is none, or a doubt. */
function onlyOne(places: readonly Place[] = [], isSource: (place: Place) => boolean): Place | null {
  if (places.length > MOST_PLACES) return null;
  const [found, other] = places.filter(isSource);
  return found && !other ? found : null;
}

/** How many letters are the same from there on. */
function sameFrom(place: Place, now: Text, at: number): number {
  let len = TELLING;
  while (at + len < now.text.length && now.text[at + len] === place.text.text[place.at + len])
    len++;
  return len;
}
