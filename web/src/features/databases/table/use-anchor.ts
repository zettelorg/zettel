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
    const first = Math.floor(scroller.scrollTop / height);
    const anchor = anchorOf(was, active, first, Math.ceil(scroller.clientHeight / height));
    if (anchor === null) return;
    const now = lines.findIndex(({ key }) => key === anchor.key);
    if (now < 0 || now === anchor.at) return;
    scroller.scrollTo({ top: scroller.scrollTop + (now - anchor.at) * height });
  }, [lines, active, height, scroller]);
}
