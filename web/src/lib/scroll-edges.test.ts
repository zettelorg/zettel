import { afterEach, expect, it, vi } from "vitest";

import { scrollNearEdges, stepAt } from "./scroll-edges";

afterEach(() => vi.unstubAllGlobals());

const box = { top: 100, bottom: 500 };

it("scrolls the faster, the nearer the pointer is to an edge, and not in the middle", () => {
  expect(stepAt(300, box)).toBe(0);
  expect(stepAt(490, box)).toBeGreaterThan(stepAt(470, box));
  expect(stepAt(470, box)).toBeGreaterThan(0);
  expect(stepAt(110, box)).toBeLessThan(stepAt(130, box));
  // Past the edge it is no faster than on it.
  expect(stepAt(900, box)).toBe(stepAt(500, box));
});

it("scrolls the innermost to its end first, by the edge that is in view, and then what is around it", () => {
  const frames: FrameRequestCallback[] = [];
  vi.stubGlobal("requestAnimationFrame", (next: FrameRequestCallback) => frames.push(next));
  vi.stubGlobal("cancelAnimationFrame", () => frames.splice(0));
  const scroller = (most: number, height: number) => {
    const element = document.createElement("div");
    let top = 0;
    Object.defineProperty(element, "scrollTop", {
      get: () => top,
      set: (to: number) => (top = Math.min(most, Math.max(0, to))),
    });
    element.getBoundingClientRect = () => new DOMRect(0, 100, 10, height);
    return element;
  };
  const [inner, outer] = [scroller(20, 700), scroller(1000, 400)];
  const stop = scrollNearEdges(() => [inner, outer], { y: 500 });
  let now = performance.now();
  const frame = (ms = 1000 / 60) => {
    now += ms;
    frames.shift()?.(now);
  };
  frame(0);
  frame();
  expect(inner.scrollTop).toBeCloseTo(14, 0);
  expect(outer.scrollTop).toBe(0);
  frame();
  // A screen that draws half as often scrolls by twice as much at a time.
  frame(2000 / 60);
  expect(inner.scrollTop).toBe(20);
  expect(outer.scrollTop).toBeCloseTo(28, 0);
  // A long break is no jump.
  frame(5000);
  expect(outer.scrollTop).toBeCloseTo(28 + 6 * 14, 0);
  stop();
  expect(frames).toHaveLength(0);
});
