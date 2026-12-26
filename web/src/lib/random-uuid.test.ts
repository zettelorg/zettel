import { expect, it, vi } from "vitest";

import { randomUuid } from "./random-uuid";

it("is a UUID of version 4, another one every time", () => {
  const made = Array.from({ length: 200 }, randomUuid);
  for (const id of made) {
    expect(id).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
  }
  expect(new Set(made).size).toBe(200);
});

it("needs nothing that a page over plain HTTP lacks", () => {
  // As in a browser that got the page without HTTPS from another computer.
  vi.spyOn(crypto, "randomUUID").mockImplementation(() => {
    throw new TypeError("crypto.randomUUID is not a function");
  });
  expect(randomUuid()).toHaveLength(36);
});
