import { expect, it, vi } from "vitest";

import { COMES_WITHIN_MS, inTime } from "./without-editor";

it("nobody waits for a file that takes for ever", async () => {
  vi.useFakeTimers();
  const code = inTime(new Promise(() => undefined));
  await vi.advanceTimersByTimeAsync(COMES_WITHIN_MS);
  expect(await code).toBeNull();
  expect(await inTime(Promise.resolve("code"))).toBe("code");
  expect(await inTime(Promise.reject(new TypeError("no connection")))).toBeNull();
});
