import type { DropMark } from "./drop-target";
import { indentOf } from "./row-parts";

/**
 * The line between two rows where a dragged page would land, moved in as far as the level it
 * would have. A page dropped into another marks that row instead, and needs no line.
 */
export function DropLine({ mark, rowHeight }: { mark: DropMark | null; rowHeight: number }) {
  if (mark === null || "on" in mark) return null;
  return (
    <div
      aria-hidden="true"
      data-drop-line=""
      style={{ top: mark.above * rowHeight - 1, left: indentOf(mark.indent) }}
      className="pointer-events-none absolute right-1 h-0.5 rounded-full bg-accent before:absolute before:-top-[3px] before:-left-1 before:size-2 before:rounded-full before:border-2 before:border-accent before:bg-sidebar"
    />
  );
}
