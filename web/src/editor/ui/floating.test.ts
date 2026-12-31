import { afterEach, expect, it, vi } from "vitest";

import { floatAt } from "./floating";

afterEach(() => vi.restoreAllMocks());

const at = (top: number) => ({ top, bottom: top + 20, left: 40, right: 90 });

/** Where the upper edge of an element of that height is put, in a window that is 600 high. */
function topOf(height: number, place: number, side: "above" | "below" = "below"): number {
  vi.stubGlobal("innerHeight", 600);
  const element = document.createElement("div");
  vi.spyOn(element, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 100, height));
  floatAt(element, at(place), side);
  return Number.parseFloat(element.style.top);
}

it("puts an element beside its place, and never outside the window", () => {
  expect(topOf(200, 100)).toBe(126);
  expect(topOf(200, 500)).toBe(294);
  // There is room on neither side.
  for (const place of [-2000, -10, 0, 300, 590, 4000])
    for (const side of ["above", "below"] as const) {
      const top = topOf(400, place, side);
      expect(top).toBeGreaterThanOrEqual(12);
      expect(top + 400).toBeLessThanOrEqual(588);
    }
});
