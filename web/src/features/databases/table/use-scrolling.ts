import { useCallback, useEffect, useEffectEvent, useRef, useState } from "react";

import { scrollTopForRow, useRowWindow } from "@/lib/rowWindow";

import type { Column } from "../columns";
import type { RowsStore } from "../rows/store";
import type { Cell } from "./cursor";
import type { Line } from "./lines";
import { useAnchor } from "./use-anchor";

/** How far ahead of what is seen the rows are read. */
const AHEAD = 60;

export interface Scrolling {
  lines: readonly Line[];
  columns: readonly Column[];
  /** Of a line, in pixels. The header is as high. */
  height: number;
  /** The cell with the keyboard. */
  at: Cell | null;
  /** Whether somebody has been in the table yet. */
  isUsed: boolean;
  rows: RowsStore;
  /** Whether there are so few lines that all of them are drawn, wherever the table ends. */
  isWhole: boolean;
}

/** How far a table is scrolled sideways so that a column is in view beside the first one, which covers the others. */
function leftFor(
  columns: readonly Column[],
  column: Cell["column"],
  box: HTMLElement,
): number | null {
  const at = columns.findIndex(({ id }) => id === column);
  const [first, ...others] = columns;
  const width = others[at - 1]?.width;
  if (first === undefined || width === undefined) return null;
  const left = others.slice(0, at - 1).reduce((sum, one) => sum + one.width, 0);
  const room = box.clientWidth - first.width;
  if (left < box.scrollLeft) return left;
  return left + width > box.scrollLeft + room ? Math.min(left, left + width - room) : null;
}

/**
 * The part of a table that is drawn. What comes and goes above it does not move it, the cell with the keyboard comes into
 * view when the person goes there, and the rows that are seen, or are about to be, are read.
 */
export function useScrolling({ lines, columns, height, at, isUsed, rows, isWhole }: Scrolling) {
  const [scroller, setScroller] = useState<HTMLElement | null>(null);
  const index = at === null ? -1 : lines.findIndex(({ key }) => key === at.line);
  const [kept, keepDrawn] = useState<string | null>(null);
  const keptAt = kept === null ? index : lines.findIndex(({ key }) => key === kept);
  const box = useRef<HTMLElement | null>(null);
  const {
    scrollRef,
    totalHeight,
    rows: drawn,
  } = useRowWindow({
    count: lines.length,
    rowHeight: height,
    pinnedIndex: keptAt < 0 ? null : keptAt,
    ...(isWhole && { overscan: lines.length }),
  });
  const attach = useCallback(
    (element: HTMLElement | null) => {
      box.current = element;
      setScroller(element);
      scrollRef(element);
    },
    [scrollRef],
  );
  const onSent = useAnchor(lines, at?.line ?? null, height, scroller);

  const [first, last] = [drawn[0]?.index ?? 0, drawn.at(-1)?.index ?? 0];
  useEffect(() => {
    for (const line of lines.slice(first, last + AHEAD)) {
      if (line.is === "missing") rows.want(line.set, line.at);
    }
  }, [lines, first, last, rows]);

  /** By the lines and columns of that moment: when others change the table, nothing is scrolled. */
  const reveal = useEffectEvent((cell: Cell) => {
    if (scroller === null) return;
    const line = lines.findIndex(({ key }) => key === cell.line);
    const top = scrollTopForRow({
      index: line,
      rowHeight: height,
      scrollTop: scroller.scrollTop,
      // The header lies over the first line of what is in view.
      viewportHeight: scroller.clientHeight - height,
      align: "nearest",
    });
    const left = leftFor(columns, cell.column, scroller) ?? scroller.scrollLeft;
    scroller.scrollTo({ top: line < 0 ? scroller.scrollTop : top, left });
  });
  const [line, column] = [at?.line, at?.column];
  useEffect(() => {
    if (isUsed && line !== undefined && column !== undefined) reveal({ line, column });
  }, [isUsed, line, column]);

  return {
    attach,
    scroller: box,
    totalHeight,
    drawn,
    activeLine: lines[index],
    /** Has a line drawn wherever somebody scrolls, in the place of the one with the keyboard. */
    keepDrawn,
    onSent,
  };
}
