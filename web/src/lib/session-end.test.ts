import { describe, expect, it, vi } from "vitest";

import { deferred } from "@/test/deferred";

import { holdSignIn, onSessionEnd, sessionHasEnded, signInHeld } from "./session-end";

describe("the end of a session", () => {
  it("is told to whoever listens, until they stop", () => {
    const heard = vi.fn();
    const stop = onSessionEnd(heard);
    sessionHasEnded();
    stop();
    sessionHasEnded();
    expect(heard).toHaveBeenCalledTimes(1);
  });
});

describe("the question to sign in", () => {
  it("waits for nothing when nothing is to be shown first", () => {
    expect(signInHeld()).toBeNull();
    const stop = holdSignIn(() => null);
    expect(signInHeld()).toBeNull();
    stop();
  });

  it("waits until everything that was to be shown has been seen, also when that fails", async () => {
    const seen = deferred();
    const broken = deferred();
    const stops = [holdSignIn(() => seen.promise), holdSignIn(() => broken.promise)];
    const held = signInHeld();
    const over = vi.fn();
    void held?.then(over);
    seen.resolve();
    await Promise.resolve();
    expect(over).not.toHaveBeenCalled();
    broken.reject(new Error("no"));
    await held;
    expect(over).toHaveBeenCalled();
    for (const stop of stops) stop();
    expect(signInHeld()).toBeNull();
  });
});
