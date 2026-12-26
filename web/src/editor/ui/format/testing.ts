import { act } from "@testing-library/react";
import { vi } from "vitest";

import type { OpenPage } from "../testing";

/**
 * Frames that a test lets pass itself: what floats at the text is put there once a frame at most.
 * The test that stops them calls `vi.unstubAllGlobals()` when it is over.
 */
export function stopFrames() {
  const waiting = new Map<number, FrameRequestCallback>();
  let asked = 0;
  vi.stubGlobal("requestAnimationFrame", (run: FrameRequestCallback) => {
    waiting.set(++asked, run);
    return asked;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => waiting.delete(id));
  return {
    waiting: () => waiting.size,
    next: () => {
      act(() => {
        const runs = [...waiting.values()];
        waiting.clear();
        for (const run of runs) run(0);
      });
    },
  };
}

/** jsdom lays nothing out. Says how far below the top of the window the text of the page is. */
export function textAt({ editor }: OpenPage, top: number): void {
  const place = { top, bottom: top + 20, left: 100, right: 140 };
  vi.spyOn(editor.view, "coordsAtPos").mockReturnValue(place);
}

/** Something around the text scrolls. Such an event does not bubble. */
export function scroll(): void {
  act(() => {
    document.body.dispatchEvent(new Event("scroll"));
  });
}
