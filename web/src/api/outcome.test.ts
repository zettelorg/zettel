import { describe, expect, it } from "vitest";

import { ApiError } from "./errors";
import { unknownOutcome, wasRefused } from "./outcome";

const refusal = new ApiError(409, "conflict", {
  code: "conflict",
  message: "no",
  field: null,
  made: null,
});
const inside = new ApiError(500, "internal", {
  code: "internal",
  message: "oops",
  field: null,
  made: null,
});
const gateway = new ApiError(502, "bad gateway");
const signedOut = new ApiError(401, "unauthenticated", {
  code: "unauthenticated",
  message: "sign in",
  field: null,
  made: null,
});

describe("whether a change is known to have failed", () => {
  it("is, when the server said no", () => {
    expect(wasRefused(refusal)).toBe(true);
    expect(unknownOutcome(refusal)).toBeNull();
  });

  it.each([
    ["no answer at all", new TypeError("Failed to fetch")],
    ["an answer from something in between", gateway],
    ["a failure inside the server", inside],
  ])("is not, after %s", (_what, error) => {
    expect(wasRefused(error)).toBe(false);
    expect(unknownOutcome(error)).toMatch(/^We don't know if this went through\./);
  });

  it("leaves a session that ended to the sign-in dialog, and nothing to say about no failure", () => {
    expect(unknownOutcome(signedOut)).toBeNull();
    expect(unknownOutcome(null)).toBeNull();
  });
});
