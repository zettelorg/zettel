import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";

import { useFormRequest } from "./use-form-request";

const tooMany = (seconds: number | null) =>
  new ApiError(
    429,
    "too many",
    { code: "rate_limited", message: "too many", field: null },
    seconds,
  );

function start(failure: ApiError) {
  const send = vi.fn((_body: { n: number }) => Promise.reject(failure));
  const client = new QueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  const { result } = renderHook(() => useFormRequest({ inputs: {}, send, done: () => undefined }), {
    wrapper,
  });
  const attempt = async () => {
    act(() => result.current.send({ n: 1 }));
    await act(() => vi.advanceTimersByTimeAsync(0));
  };
  return { send, result, attempt };
}

describe("a form that was told to wait", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("sends nothing until the time the server named is over, then forgets the refusal", async () => {
    const { send, result, attempt } = start(tooMany(30));
    await attempt();
    expect(result.current.waiting).toBe(true);
    expect(result.current.problem).toEqual({
      at: "form",
      message: "Too many attempts. Wait 30 seconds, then try again.",
    });

    await attempt();
    expect(send).toHaveBeenCalledTimes(1);

    await act(() => vi.advanceTimersByTimeAsync(29_999));
    expect(result.current.waiting).toBe(true);
    await act(() => vi.advanceTimersByTimeAsync(1));
    // The cache tells its listeners a tick later.
    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(result.current.waiting).toBe(false);
    expect(result.current.problem).toBeNull();

    await attempt();
    expect(send).toHaveBeenCalledTimes(2);
  });

  it("holds nothing when the server named no time", async () => {
    const { send, result, attempt } = start(tooMany(null));
    await attempt();
    expect(result.current.waiting).toBe(false);
    expect(result.current.problem?.message).toBe(
      "Too many attempts. Wait a moment, then try again.",
    );
    await attempt();
    expect(send).toHaveBeenCalledTimes(2);
  });
});
