import { useEffect, useRef } from "react";

import { Button } from "@/ui";

import { focusStill } from "@/lib/focus";
import type { BrowserTrip } from "./browser-trip";
import { stopInBrowser } from "./leave";

export interface GoOnInBrowserProps {
  trip: Extract<BrowserTrip, { state: "waiting" }>;
}

/**
 * In the desktop app, while the person signs in in the browser of the system. This page hears
 * nothing of how that goes: the app takes its window on when it is done, or to the sign-in page,
 * which says what happened.
 *
 * Nobody waits any more once this is gone, whether it was "Cancel", a dialog that was closed or
 * another screen: the app would otherwise take the window away from what the person does by then.
 */
export function GoOnInBrowser({ trip: { name, openAgain, stop } }: GoOnInBrowserProps) {
  const group = useRef<HTMLDivElement>(null);
  const leaving = useRef<number | undefined>(undefined);
  useEffect(() => {
    // Not for a screen that is only drawn a second time, as React does with each while it is developed.
    window.clearTimeout(leaving.current);
    // The button that had focus is gone.
    focusStill(group.current);
    return () => {
      leaving.current = window.setTimeout(stopInBrowser);
    };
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
