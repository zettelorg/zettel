import { useEffect, useRef } from "react";

import { Button } from "@/ui";

import type { BrowserTrip } from "./browser-trip";

export interface GoOnInBrowserProps {
  trip: Extract<BrowserTrip, { state: "waiting" }>;
}

/**
 * In the desktop app, while the person signs in in the browser of the system. This page hears
 * nothing of how that goes: the app takes its window on when it is done, or to the sign-in page,
 * which says what happened.
 */
export function GoOnInBrowser({ trip: { name, openAgain, stop } }: GoOnInBrowserProps) {
  const group = useRef<HTMLDivElement>(null);
  // The button that had focus is gone.
  useEffect(() => {
    group.current?.focus();
  }, []);
  return (
    <div
      ref={group}
      role="group"
      aria-label="Go on in your browser"
      tabIndex={-1}
      className="grid gap-3 outline-none"
    >
      <p role="status" className="text-base font-medium text-ink">
        Go on in your browser
      </p>
      <p className="text-sm text-pretty text-ink-muted">
        Sign in to {name} there, and say yes when you are asked whether to let this app in. This
        window then goes on by itself.
      </p>
      <div className="flex flex-wrap gap-2">
        <Button onClick={openAgain}>Open the browser again</Button>
        <Button onClick={stop}>Cancel</Button>
      </div>
    </div>
  );
}
