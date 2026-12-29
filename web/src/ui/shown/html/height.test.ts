import { describe, expect, it } from "vitest";

import { follow, HTML_HEIGHT, MOST_BY_ITSELF, within } from "./height";

describe("how high an HTML block is", () => {
  // The number itself, and not only its name: with the name alone, one that is a thousand times
  // larger would pass every test that compares with it.
  it("is 600 pixels at most by itself, whatever it says, which is less than its writer may choose", () => {
    expect(follow(null, 1e9).height).toBe(600);
    expect(follow(follow(null, 100), 1e9).height).toBe(600);
    expect(MOST_BY_ITSELF).toBeLessThan(HTML_HEIGHT.max);
    expect(follow(null, 1).height).toBe(HTML_HEIGHT.min);
  });

  it("is what somebody chose, within what is stored and in whole pixels", () => {
    expect(within(300.4)).toBe(300);
    expect(within(1e9)).toBe(HTML_HEIGHT.max);
    expect(within(-5)).toBe(HTML_HEIGHT.min);
    expect(HTML_HEIGHT).toEqual({ min: 40, max: 2000 });
  });
});
