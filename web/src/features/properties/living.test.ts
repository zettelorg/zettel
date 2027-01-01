import { expect, it, vi } from "vitest";

import { Living } from "./living";

const one = (isIdle: () => boolean) => ({ writes: { isIdle, close: vi.fn() } });

it("gives the same one to whoever asks twice before it is looked at, as React does in development", () => {
  const living = new Living<ReturnType<typeof one>>();
  const make = vi.fn(() => one(() => true));
  const first = living.of("a", make);
  expect(living.of("a", make)).toBe(first);
  expect(make).toHaveBeenCalledTimes(1);
  expect(first.writes.close).not.toHaveBeenCalled();
});

it("closes one that nobody has looked at since", async () => {
  const living = new Living<ReturnType<typeof one>>();
  const first = living.of("a", () => one(() => true));
  await Promise.resolve();
  expect(living.of("a", () => one(() => true))).not.toBe(first);
  expect(first.writes.close).toHaveBeenCalledTimes(1);
});
