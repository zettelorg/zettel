import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";

import { ApiError } from "./api/client";
import { shouldRetryQuery } from "./query-retry";

describe("shouldRetryQuery", () => {
  it.each([400, 401, 403, 404, 408, 409, 422, 429, 499])("never retries a %i", (status) => {
    expect(shouldRetryQuery(0, new ApiError(status, "refused"))).toBe(false);
  });

  it.each([500, 502, 503, 504])("retries a %i once", (status) => {
    const error = new ApiError(status, "down");
    expect(shouldRetryQuery(0, error)).toBe(true);
    expect(shouldRetryQuery(1, error)).toBe(false);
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
    // `fetchQuery` turns retries off unless told otherwise, so the policy is passed here.
    const result = client.fetchQuery({ queryKey: ["x"], queryFn, retry: shouldRetryQuery });
    await expect(result).rejects.toThrow("failed");
    expect(queryFn).toHaveBeenCalledTimes(requests);
  });
});
