import type { Block, BlockChange } from "@/api/types";
import { ALONE, DRAWN_AT_ONCE, looksOf, type Look } from "@/features/blocks";

/** What became of a block between two texts. */
export type Mark = Exclude<BlockChange["change"], "same">;

/** One block to draw, with what became of it. */
export interface Line {
  mark: Mark | null;
  block: Block;
  look: Look;
  /** What a changed block was in the older text. */
  before: Block | null;
}

type Drawn = Omit<Line, "look">;

function drawnOf(change: BlockChange): Drawn {
  switch (change.change) {
    case "same":
      return { mark: null, block: change.block, before: null };
    case "added":
    case "removed":
    case "moved":
      return { mark: change.change, block: change.block, before: null };
    case "changed":
      return { mark: "changed", block: change.after, before: change.before };
  }
}

/** How a block is drawn that stands for itself, away from the text it was in. */
export const lookAlone = (block: Block): Look => looksOf([block])[0] ?? ALONE;

/**
 * The blocks to draw, from top to bottom. The numbers of a list and the box of a callout are those
 * of the newer text. A block that only the older text has is drawn for itself, since nothing says
 * what stood around it there.
 */
export function linesOf(changes: readonly BlockChange[]): Line[] {
  const drawn = changes.map(drawnOf);
  const newer = drawn.filter(({ mark }) => mark !== "removed").map(({ block }) => block);
  const looks = looksOf(newer);
  let at = 0;
  return drawn.map((one) => ({
    ...one,
    look: one.mark === "removed" ? lookAlone(one.block) : (looks[at++] ?? ALONE),
  }));
}

/** How many blocks each thing happened to. */
export type Counts = Record<Mark, number>;

export function countsOf(changes: readonly BlockChange[]): Counts {
  const counts: Counts = { added: 0, removed: 0, changed: 0, moved: 0 };
  for (const { change } of changes) if (change !== "same") counts[change] += 1;
  return counts;
}

export const totalOf = (counts: Counts): number =>
  counts.added + counts.removed + counts.changed + counts.moved;

/** A run of blocks that are the same in both texts is folded when it is longer than this. */
export const FOLD_OVER = 40;
/** How many of them stay in sight at each end of the run, next to what is different. */
export const KEPT_AROUND = 3;

export type Item =
  | { is: "line"; at: number; line: Line }
  /** `key` names the fold for as long as the text is shown: the place of its first line. */
  | { is: "fold"; key: number; count: number };

/** Where the runs of unchanged lines are: `[from, to)`. */
function runsOf(lines: readonly Line[]): [number, number][] {
  const runs: [number, number][] = [];
  let at = 0;
  while (at < lines.length) {
    if (lines[at]?.mark !== null) {
      at += 1;
      continue;
    }
    const from = at;
    while (at < lines.length && lines[at]?.mark === null) at += 1;
    runs.push([from, at]);
  }
  return runs;
}

/**
 * What is drawn of a text with changes in it: every line, except the middle of each long run of
 * lines that are the same in both, which is folded. `opened` says how many lines of a fold were
 * asked for, from its top. A text without any change is not folded: it is all there is to read.
 */
export function foldedItems(lines: readonly Line[], opened: ReadonlyMap<number, number>): Item[] {
  const folds = new Map<number, number>();
  if (lines.some(({ mark }) => mark !== null)) {
    for (const [from, to] of runsOf(lines)) {
      if (to - from > FOLD_OVER) folds.set(from + KEPT_AROUND, to - KEPT_AROUND);
    }
  }
  const items: Item[] = [];
  let at = 0;
  while (at < lines.length) {
    const end = folds.get(at);
    const line = lines[at];
    if (end === undefined) {
      if (line !== undefined) items.push({ is: "line", at, line });
      at += 1;
      continue;
    }
    const shown = Math.min(end, at + (opened.get(at) ?? 0));
    lines.slice(at, shown).forEach((one, by) => items.push({ is: "line", at: at + by, line: one }));
    if (shown < end) items.push({ is: "fold", key: at, count: end - shown });
    at = end;
  }
  return items;
}

/** A fold that was asked for: a part more of it is drawn, never thousands of lines in one go. */
export function openedMore(
  opened: ReadonlyMap<number, number>,
  key: number,
): ReadonlyMap<number, number> {
  return new Map(opened).set(key, (opened.get(key) ?? 0) + DRAWN_AT_ONCE);
}
