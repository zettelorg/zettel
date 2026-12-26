import { afterEach, describe, expect, it, vi } from "vitest";

import { backoff, onWake, wasGood } from "./backoff";

afterEach(() => vi.restoreAllMocks());

describe("backoff", () => {
  it("doubles from one second to thirty, each around its middle", () => {
    vi.spyOn(Math, "random").mockReturnValue(0.5);
    expect([0, 1, 2, 3, 4, 5, 6, 40].map(backoff)).toEqual([
      1000, 2000, 4000, 8000, 16_000, 30_000, 30_000, 30_000,
    ]);
  });

  it("spreads every wait from half of it to one and a half times", () => {
    vi.spyOn(Math, "random").mockReturnValue(0);
    expect(backoff(1)).toBe(1000);
    vi.spyOn(Math, "random").mockReturnValue(0.999);
    expect(backoff(1)).toBeCloseTo(2998, 0);
  });
});

describe("a good connection", () => {
  it("is one that held for a minute", () => {
    const now = performance.now();
    expect(wasGood(null)).toBe(false);
    expect(wasGood(now - 59_000)).toBe(false);
    expect(wasGood(now - 60_000)).toBe(true);
  });
});

describe("waking", () => {
  it("is when the network is back, or somebody looks at the tab again", () => {
    const wake = vi.fn();
    const stop = new AbortController();
    onWake(wake, stop.signal);
    window.dispatchEvent(new Event("online"));
    expect(wake).toHaveBeenCalledTimes(1);
    const visibility = vi.spyOn(document, "visibilityState", "get");
    visibility.mockReturnValue("hidden");
    document.dispatchEvent(new Event("visibilitychange"));
    expect(wake).toHaveBeenCalledTimes(1);
    visibility.mockReturnValue("visible");
    document.dispatchEvent(new Event("visibilitychange"));
    expect(wake).toHaveBeenCalledTimes(2);
    stop.abort();
    window.dispatchEvent(new Event("online"));
    expect(wake).toHaveBeenCalledTimes(2);
  });
});
