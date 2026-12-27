import { act } from "@testing-library/react";
import { vi } from "vitest";

import type { OpenPage } from "../testing";
import * as formatParts from "./formatParts";
import type { FormatParts } from "./lazy";

/**
 * A way to fetch a part of the editor that the test ends when it wants to: `parts` come when it
 * says so, or fail to. A page gets `load` in place of its own way to fetch them.
 */
export function slowParts<Parts>(parts: Parts) {
  const ends: { arrive: (parts: Parts) => void; fail: (error: unknown) => void }[] = [];
  const load = vi.fn(
    () =>
      new Promise<Parts>((arrive, fail) => {
        ends.push({ arrive, fail });
      }),
  );
  const end = (how: (last: (typeof ends)[number]) => void) =>
    act(async () => {
      const last = ends.pop();
      if (last) how(last);
      await Promise.resolve();
    });
  return {
    load,
    /** They have come. */
    arrive: () => end(({ arrive }) => arrive(parts)),
    /** They could not be fetched, as without a connection. */
    fail: () => end(({ fail }) => fail(new TypeError("Failed to fetch"))),
  };
}

/**
 * What draws the bar over marked text, the link editor and the entries of a block's menu, fetched
 * when the test says so. A page gets it as `loadFormat`.
 */
export const slowFormat = () => slowParts<FormatParts>(formatParts);

/**
 * A browser that says when it has nothing else to do only when the test lets it. The test that
 * uses it calls `vi.unstubAllGlobals()` when it is over.
 */
export function stopIdling() {
  const waiting = new Map<number, IdleRequestCallback>();
  let asked = 0;
  vi.stubGlobal("requestIdleCallback", (run: IdleRequestCallback) => {
    waiting.set(++asked, run);
    return asked;
  });
  vi.stubGlobal("cancelIdleCallback", (id: number) => waiting.delete(id));
  return {
    waiting: () => waiting.size,
    /** The browser has nothing else to do. */
    idle: () => {
      act(() => {
        const runs = [...waiting.values()];
        waiting.clear();
        for (const run of runs) run({ didTimeout: false, timeRemaining: () => 50 });
      });
    },
  };
}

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
