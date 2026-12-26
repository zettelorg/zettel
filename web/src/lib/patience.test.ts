import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { PATIENCE, patiently } from "./patience";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

const never = () => new Promise<never>(() => undefined);

describe("patiently", () => {
  it("answers with what the request answers", async () => {
    await expect(patiently(() => Promise.resolve(7))).resolves.toBe(7);
    await expect(patiently(() => Promise.reject(new Error("refused")))).rejects.toThrow("refused");
  });

  it("gives a request up that says nothing for too long, and tells the request so", async () => {
    let given: AbortSignal | null = null;
    const answer = patiently((signal) => {
      given = signal;
      return never();
    });
    const failed = expect(answer).rejects.toThrow("did not answer in time");
    await vi.advanceTimersByTimeAsync(PATIENCE - 1);
    expect(given).toMatchObject({ aborted: false });
    await vi.advanceTimersByTimeAsync(1);
    await failed;
    expect(given).toMatchObject({ aborted: true });
  });

  it("measures from the last sign of life, so a slow answer that keeps coming is waited for", async () => {
    let finish: (value: string) => void = () => undefined;
    const answer = patiently((_signal, alive) => {
      const beat = setInterval(alive, PATIENCE / 2);
      return new Promise<string>((resolve) => {
        finish = (value) => {
          clearInterval(beat);
          resolve(value);
        };
      });
    });
    await vi.advanceTimersByTimeAsync(PATIENCE * 5);
    finish("all of it");
    await expect(answer).resolves.toBe("all of it");
  });

  it("gives up after the last sign of life, when no more comes", async () => {
    const answer = patiently((_signal, alive) => {
      setTimeout(alive, PATIENCE / 2);
      return never();
    });
    const failed = expect(answer).rejects.toThrow("did not answer in time");
    await vi.advanceTimersByTimeAsync(PATIENCE * 1.5 - 1);
    await vi.advanceTimersByTimeAsync(1);
    await failed;
  });

  it("gives the request up when it is told to stop", () => {
    const stop = new AbortController();
    let given: AbortSignal | null = null;
    void patiently((signal) => {
      given = signal;
      return never();
    }, stop.signal).catch(() => undefined);
    stop.abort();
    expect(given).toMatchObject({ aborted: true });
  });
});
