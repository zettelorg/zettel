import type { Transaction } from "@tiptap/pm/state";
import { AttrStep } from "@tiptap/pm/transform";

/**
 * The stretch of the new page that a change wrote, or `null` for none. A change of an attribute
 * moves nothing, and still makes its block another one.
 */
export function changedStretch(tr: Transaction): [number, number] | null {
  let from = Infinity;
  let to = -Infinity;
  const widen = (index: number, start: number, end: number) => {
    const later = tr.mapping.slice(index + 1);
    from = Math.min(from, later.map(start, -1));
    to = Math.max(to, later.map(end, 1));
  };
  tr.steps.forEach((step, index) => {
    if (step instanceof AttrStep) widen(index, step.pos, step.pos + 1);
    step.getMap().forEach((_oldStart, _oldEnd, start, end) => widen(index, start, end));
  });
  return from <= to ? [from, to] : null;
}
