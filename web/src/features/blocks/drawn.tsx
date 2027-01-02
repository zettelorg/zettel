import { useEffect, useRef, useState } from "react";

import { Button } from "@/ui";

/** How many blocks are drawn in one go. A page can have 20,000. */
export const DRAWN_AT_ONCE = 200;

const whole = new Intl.NumberFormat();

/**
 * How much of a long list is drawn: a first part, and a part more each time `more` is called. The
 * count starts anew when the list is another one (give the component that calls this a `key`).
 */
export function useDrawn(count: number, step: number = DRAWN_AT_ONCE) {
  const [wanted, setWanted] = useState(step);
  const shown = Math.min(count, wanted);
  /** Draws as many as it takes for the one with this number to be among them. */
  const upTo = (at: number) => setWanted((was) => Math.max(was, at + 1));
  return { shown, left: count - shown, more: () => setWanted(shown + step), upTo };
}

export interface MoreBelowProps {
  /** How many are not drawn yet. Nothing is shown when none are left. */
  left: number;
  onMore: () => void;
  step?: number;
}

/**
 * The end of what is drawn of a long text: a button that draws the next part. It presses itself
 * when the reader comes near it, so that reading on needs no hand, and stays a button for the
 * keyboard and for where the browser cannot tell.
 */
export function MoreBelow({ left, onMore, step = DRAWN_AT_ONCE }: MoreBelowProps) {
  const end = useRef<HTMLDivElement>(null);
  const latest = useRef(onMore);
  useEffect(() => {
    latest.current = onMore;
  });
  const isMore = left > 0;
  useEffect(() => {
    const element = end.current;
    if (!isMore || element === null || typeof IntersectionObserver === "undefined")
      return undefined;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) latest.current();
      },
      { rootMargin: "600px 0px" },
    );
    observer.observe(element);
    return () => observer.disconnect();
    // Watched anew after each part, since the end may still be in sight.
  }, [isMore, left]);
  if (!isMore) return null;
  const next = Math.min(left, step);
  return (
    <div ref={end} className="mt-6 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
      <Button size="sm" onClick={onMore}>
        Show {whole.format(next)} more {next === 1 ? "block" : "blocks"}
      </Button>
      <span className="text-ink-muted">{whole.format(left)} are not shown yet.</span>
    </div>
  );
}
