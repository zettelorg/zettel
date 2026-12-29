import { expect, it, vi } from "vitest";

import { complain, nameOf, safely } from "./safely.ts";

it("names a failed load by its short name, and not by its words, which have the address in them", () => {
  const failed = Object.assign(
    new Error(
      "ERR_CONNECTION_REFUSED (-102) loading 'https://notes.example.org/w/family?secret=1'",
    ),
    { code: "ERR_CONNECTION_REFUSED", errno: -102 },
  );
  expect(nameOf(failed)).toBe("ERR_CONNECTION_REFUSED");
});

it.each([
  [new Error("the list could not be written"), "the list could not be written"],
  [Object.assign(new Error("no name"), { code: "" }), "no name"],
  [Object.assign(new Error("a number is no name"), { code: 7 }), "a number is no name"],
  ["only words", "only words"],
])("says of %o what our own code said", (error, said) => {
  expect(nameOf(error)).toBe(said);
});

it("writes down what went wrong, and the handler has done nothing", () => {
  const written = vi.spyOn(console, "error").mockReturnValue();
  try {
    const failing = safely("a handler", (given: number) => {
      throw new Error(`could not take ${String(given)}`);
    });
    expect(() => {
      failing(3);
    }).not.toThrow();
    complain(
      "a load",
      Object.assign(new Error("loading 'https://x.example/'"), { code: "ERR_FAILED" }),
    );
    expect(written.mock.calls).toEqual([
      ["zettel-desktop: a handler: could not take 3"],
      ["zettel-desktop: a load: ERR_FAILED"],
    ]);
  } finally {
    written.mockRestore();
  }
});
