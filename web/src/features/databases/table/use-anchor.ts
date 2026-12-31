import { useLayoutEffect, useRef } from "react";

import type { Line } from "./lines";

interface Anchor {
  key: string;
  at: number;
}

/** The line that has to stay where it is: the one that the person is in, if it is in view, or the first one in view. */
function anchorOf(
  lines: readonly Line[],
  active: string | null,
  first: number,
  count: number,
): Anchor | null {
  const at = active === null ? -1 : lines.findIndex(({ key }) => key === active);
  if (active !== null && at >= first && at < first + count) return { key: active, at };
  const top = lines[first];
  return top === undefined ? null : { key: top.key, at: first };
}

/** What is in view: the first line, and how many there are. */
export interface InView {
  first: number;
  count: number;
}

/** By how many lines the one that has to stay was pushed down, or pulled up. */
export function pushedBy(
  was: readonly Line[],
  now: readonly Line[],
  active: string | null,
  { first, count }: InView,
): number {
  const anchor = anchorOf(was, active, first, count);
  const at = anchor === null ? -1 : now.findIndex(({ key }) => key === anchor.key);
  return anchor === null || at < 0 ? 0 : at - anchor.at;
}

/**
 * Keeps the rows under the eye and under the hand where they are when others come, go or move above them: the list is
 * scrolled by just as much as they were pushed. At the very top nothing is above, and new rows are to be seen there, unless
 * somebody has the pointer or the keyboard in the table.
 */
export function useAnchor(
  lines: readonly Line[],
  active: string | null,
  height: number,
  scroller: HTMLElement | null,
): void {
  const before = useRef(lines);
  useLayoutEffect(() => {
    const was = before.current;
    before.current = lines;
    if (was === lines || scroller === null) return;
    const isInUse = scroller.matches(":hover, :focus-within");
    if (scroller.scrollTop === 0 && !isInUse) return;
    const inView = {
      first: Math.floor(scroller.scrollTop / height),
      count: Math.ceil(scroller.clientHeight / height),
    };
    const by = pushedBy(was, lines, active, inView);
    if (by !== 0) scroller.scrollTo({ top: scroller.scrollTop + by * height });
  }, [lines, active, height, scroller]);
}
