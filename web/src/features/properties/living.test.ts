import { afterEach, expect, it, vi } from "vitest";

import { Living } from "./living";

afterEach(() => void vi.useRealTimers());

const one = (isIdle: () => boolean) => ({ writes: { isIdle, close: vi.fn() } });

it("gives the same one to whoever asks twice before it is looked at, as React does in development", () => {
  const living = new Living<ReturnType<typeof one>>();
  const make = vi.fn(() => one(() => true));
  const first = living.of("a", make);
  expect(living.of("a", make)).toBe(first);
  expect(make).toHaveBeenCalledTimes(1);
  expect(first.writes.close).not.toHaveBeenCalled();
});

it("closes one that nobody has looked at since", () => {
  vi.useFakeTimers();
  const living = new Living<ReturnType<typeof one>>();
  const first = living.of("a", () => one(() => true));
  vi.runAllTimers();
  expect(living.of("a", () => one(() => true))).not.toBe(first);
  expect(first.writes.close).toHaveBeenCalledTimes(1);
});

it("keeps every one that is on the screen, for as long as the last of them looks at it", () => {
  vi.useFakeTimers();
  const living = new Living<ReturnType<typeof one>>();
  const first = living.of("a", () => one(() => true));
  const gone = [living.hold(first), living.hold(first)];
  vi.runAllTimers();
  living.of("b", () => one(() => true));
  gone[0]?.();
  living.of("c", () => one(() => true));
  expect(first.writes.close).not.toHaveBeenCalled();
  gone[1]?.();
  living.of("d", () => one(() => true));
  expect(first.writes.close).toHaveBeenCalledTimes(1);
});
