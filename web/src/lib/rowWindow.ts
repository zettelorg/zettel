import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";

import { clamp } from "./clamp";

/**
 * Row windowing for long lists and trees whose rows all have one height. Only the rows near the
 * viewport are in the DOM, so a 10,000-row tree costs the same as a 50-row one.
 */

export const DEFAULT_OVERSCAN = 6;
/** The most rows rendered at once, the pinned row included. */
export const DEFAULT_MAX_ROWS = 60;

export interface RowRangeInput {
  /** How many rows the list has. */
  count: number;
  /** Index of the first row that is at least partly in view. */
  firstVisible: number;
  /** How many rows can be in view at once, counting a partly shown one. */
  visibleRows: number;
  /** Rows rendered beyond each edge, so a fast scroll does not show a gap. */
  overscan: number;
  /** The cap on rendered rows. Overscan shrinks to respect it; rows in view are never dropped. */
  maxRows: number;
}

/** A half-open range of row indexes: `start` is rendered, `end` is not. */
export interface RowRange {
  start: number;
  end: number;
}

/** Which rows to render. Pure, so the arithmetic is tested without a DOM. */
export function computeRowRange(input: RowRangeInput): RowRange {
  const count = Math.max(0, Math.floor(input.count));
  if (count === 0) return { start: 0, end: 0 };
  const visible = clamp(Math.floor(input.visibleRows), 1, count);
  // A list scrolled past its end (rows were removed) still shows its last screenful.
  const first = clamp(Math.floor(input.firstVisible), 0, count - visible);
  const spare = Math.max(0, input.maxRows - visible);
  const overscan = Math.max(0, Math.floor(input.overscan));
  // Near either end the unused overscan goes to the other side.
  const before = Math.min(overscan, first, Math.floor(spare / 2));
  const after = Math.min(overscan, count - first - visible, spare - before);
  return { start: first - before, end: first + visible + after };
}

export type RowAlign = "nearest" | "start" | "center";

export interface ScrollTargetInput {
  index: number;
  rowHeight: number;
  scrollTop: number;
  viewportHeight: number;
  align: RowAlign;
}

/** The `scrollTop` that brings a row into view. `nearest` moves only as far as it must. */
export function scrollTopForRow(input: ScrollTargetInput): number {
  const { rowHeight, scrollTop, viewportHeight } = input;
  const top = input.index * rowHeight;
  const bottomAligned = top + rowHeight - viewportHeight;
  switch (input.align) {
    case "start":
      return top;
    case "center":
      return Math.max(0, top - (viewportHeight - rowHeight) / 2);
    case "nearest":
      if (top < scrollTop) return top;
      return Math.max(scrollTop, bottomAligned);
  }
}

export interface RowWindowOptions {
  count: number;
  /** In pixels. Every row has this height. */
  rowHeight: number;
  overscan?: number;
  maxRows?: number;
  /**
   * A row that stays rendered when it scrolls out of view: the one with keyboard focus, so focus
   * is not lost and the arrow keys keep working from where the user was.
   */
  pinnedIndex?: number | null;
}

export interface WindowRow {
  index: number;
  /** Pixels from the top of the list. Position the row absolutely at this offset. */
  top: number;
}

export interface RowWindow {
  /** Give this to the scrolling element's `ref`. */
  scrollRef: (element: HTMLElement | null) => void;
  /** The height of the whole list. Give it to the element that holds the rows. */
  totalHeight: number;
  /** The rows to render, in order. */
  rows: readonly WindowRow[];
  /** Scrolls a row into view. Call it when keyboard navigation moves the active row. */
  scrollToIndex: (index: number, align?: RowAlign) => void;
}

function subscribeTo(element: HTMLElement | null, kind: "scroll" | "resize") {
  return (notify: () => void) => {
    if (element === null) return () => undefined;
    if (kind === "scroll") {
      element.addEventListener("scroll", notify, { passive: true });
      return () => {
        element.removeEventListener("scroll", notify);
      };
    }
    const observer = new ResizeObserver(notify);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  };
}

function withPinned(range: RowRange, pinned: number | null, count: number): number[] {
  const indexes = Array.from(
    { length: range.end - range.start },
    (_, offset) => range.start + offset,
  );
  if (pinned === null || pinned < 0 || pinned >= count) return indexes;
  if (pinned < range.start) indexes.unshift(pinned);
  if (pinned >= range.end) indexes.push(pinned);
  return indexes;
}

/**
 * ```tsx
 * const { scrollRef, totalHeight, rows } = useRowWindow({ count: pages.length, rowHeight: 30 });
 * <div ref={scrollRef} className="overflow-y-auto">
 *   <div style={{ height: totalHeight }} className="relative">
 *     {rows.map(({ index, top }) => (
 *       <Row key={pages[index].id} style={{ top, height: 30 }} className="absolute inset-x-0" />
 *     ))}
 *   </div>
 * </div>
 * ```
 *
 * Destructure the result as above: the hooks lint takes an object with a ref in it for a ref.
 *
 * The component re-renders when the first visible row or the number of rows in view changes, not
 * on every scrolled pixel.
 *
 * When `rowHeight` changes (rows are taller on a touch screen), the row that was at the top is
 * scrolled back to the top, wherever in the list it is.
 *
 * When the list shrinks, the range is clamped to what is left: a list scrolled past its new end
 * shows its last rows, and a `pinnedIndex` beyond the end is ignored. The focused row may be one
 * of those removed, and the hook cannot know where focus belongs: clamp your active index to
 * `count - 1` and focus that row, or focus leaves the list.
 */
export function useRowWindow(options: RowWindowOptions): RowWindow {
  const { count, rowHeight, pinnedIndex = null } = options;
  const overscan = options.overscan ?? DEFAULT_OVERSCAN;
  const maxRows = options.maxRows ?? DEFAULT_MAX_ROWS;
  const [element, setElement] = useState<HTMLElement | null>(null);

  const subscribeScroll = useMemo(() => subscribeTo(element, "scroll"), [element]);
  const subscribeResize = useMemo(() => subscribeTo(element, "resize"), [element]);
  const firstVisible = useSyncExternalStore(subscribeScroll, () =>
    element === null ? 0 : Math.floor(element.scrollTop / rowHeight),
  );
  // One more than fits exactly: at most scroll positions a row is cut off at each edge.
  const visibleRows = useSyncExternalStore(subscribeResize, () =>
    element === null ? 0 : Math.ceil(element.clientHeight / rowHeight) + 1,
  );

  const rows = useMemo(() => {
    const pinned = pinnedIndex !== null && pinnedIndex >= 0 && pinnedIndex < count;
    const range = computeRowRange({
      count,
      firstVisible,
      visibleRows,
      overscan,
      // The pinned row may fall outside the range, so one place is kept for it.
      maxRows: pinned ? maxRows - 1 : maxRows,
    });
    return withPinned(range, pinnedIndex, count).map((index) => ({
      index,
      top: index * rowHeight,
    }));
  }, [count, firstVisible, visibleRows, overscan, maxRows, pinnedIndex, rowHeight]);

  // The row at the top, as last seen at the current row height. When the height changes, the
  // scroll position is no guide to it: a shorter list has already made the browser pull the
  // position back, so the row is remembered and scrolled to again.
  const anchor = useRef({ rowHeight, topRow: 0 });
  useEffect(() => {
    const last = anchor.current;
    if (last.rowHeight === rowHeight) {
      anchor.current = { rowHeight, topRow: firstVisible };
      return;
    }
    anchor.current = { rowHeight, topRow: last.topRow };
    element?.scrollTo({ top: last.topRow * rowHeight });
  }, [element, rowHeight, firstVisible]);

  const scrollToIndex = useCallback(
    (index: number, align: RowAlign = "nearest") => {
      if (element === null || count === 0) return;
      const top = scrollTopForRow({
        index: clamp(index, 0, count - 1),
        rowHeight,
        scrollTop: element.scrollTop,
        viewportHeight: element.clientHeight,
        align,
      });
      element.scrollTo({ top });
    },
    [element, count, rowHeight],
  );

  return { scrollRef: setElement, totalHeight: count * rowHeight, rows, scrollToIndex };
}
