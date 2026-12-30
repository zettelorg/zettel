import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";

import { ApiError } from "./errors";
import { queryRetryDelay, shouldRetryQuery } from "./query-retry";

describe("shouldRetryQuery", () => {
  it.each([400, 401, 403, 404, 408, 409, 422, 429, 499])("never retries a %i", (status) => {
    expect(shouldRetryQuery(0, new ApiError(status, "refused"))).toBe(false);
  });

  it.each([500, 502, 503, 504])("retries a %i once", (status) => {
    const error = new ApiError(status, "down");
    expect(shouldRetryQuery(0, error)).toBe(true);
    expect(shouldRetryQuery(1, error)).toBe(false);
  });

  it("retries a 429 once, after the time that the server says, if that is soon", () => {
    const soon = new ApiError(429, "later", null, 2);
    expect(shouldRetryQuery(0, soon)).toBe(true);
    expect(shouldRetryQuery(1, soon)).toBe(false);
    expect(queryRetryDelay(0, soon)).toBe(2000);
    expect(shouldRetryQuery(0, new ApiError(429, "much later", null, 90))).toBe(false);
    expect(queryRetryDelay(0, new ApiError(503, "down"))).toBe(1000);
  });

  it("asks again when the server says that it is back, and never later than somebody can wait", () => {
    const away = (seconds: number | null) =>
      new ApiError(
        503,
        "away",
        { code: "unavailable", message: "away", field: null, made: null },
        seconds,
      );
    expect(shouldRetryQuery(0, away(3))).toBe(true);
    expect(shouldRetryQuery(1, away(3))).toBe(false);
    expect(queryRetryDelay(0, away(3))).toBe(3000);
    expect(shouldRetryQuery(0, away(600))).toBe(true);
    expect(queryRetryDelay(0, away(600))).toBe(5000);
    expect(queryRetryDelay(0, away(null))).toBe(1000);
  });

  it("retries a failed connection once", () => {
    const error = new TypeError("Failed to fetch");
    expect(shouldRetryQuery(0, error)).toBe(true);
    expect(shouldRetryQuery(1, error)).toBe(false);
  });

  it.each([
    [404, 1],
    [503, 2],
  ])("as the client's policy, a %i is requested %i time(s)", async (status, requests) => {
    const client = new QueryClient({ defaultOptions: { queries: { retryDelay: 0 } } });
    const queryFn = vi.fn().mockRejectedValue(new ApiError(status, "failed"));
    const result = client.query({ queryKey: ["x"], queryFn, retry: shouldRetryQuery });
    await expect(result).rejects.toThrow("failed");
    expect(queryFn).toHaveBeenCalledTimes(requests);
  });
});
