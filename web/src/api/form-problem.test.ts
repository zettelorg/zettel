import { describe, expect, it } from "vitest";

import { ApiError } from "./errors";
import { problemOf } from "./form-problem";
import type { ApiErrorCode } from "./types";

function failure(
  code: ApiErrorCode,
  field: string | null = null,
  retryAfter: number | null = null,
) {
  return new ApiError(
    400,
    `POST failed: ${code}`,
    { code, message: `the ${code}`, field, made: null },
    retryAfter,
  );
}

const inputs = { email: "email", "account.with.email": "email", password: "password" } as const;
const words = { inputs };

describe("where a failed request is shown", () => {
  it("is nowhere while nothing failed", () => {
    expect(problemOf(null, words)).toBeNull();
  });

  it("is the input that the server names", () => {
    expect(problemOf(failure("bad_request", "password"), words)).toEqual({
      at: "password",
      message: "The bad_request",
    });
  });

  it("follows the path of a nested field to its input", () => {
    expect(problemOf(failure("email_taken", "account.with.email"), words)?.at).toBe("email");
  });

  it.each([null, "token", "display_name"])(
    "is the form as a whole for a field it has no input for (%s)",
    (field) => {
      expect(problemOf(failure("bad_request", field), words)).toEqual({
        at: "form",
        message: "The bad_request",
      });
    },
  );

  it("prefers the form's own sentence for a code", () => {
    const own = { invalid_credentials: "These two do not match." };
    expect(problemOf(failure("invalid_credentials"), { inputs, own })?.message).toBe(
      "These two do not match.",
    );
    expect(problemOf(failure("internal"), { inputs, own })?.message).toBe(
      "Something went wrong on the server. Try again.",
    );
  });

  it("knows which input a code is about when the server names none", () => {
    const about = { email_taken: "email" } as const;
    expect(problemOf(failure("email_taken"), { inputs, about })?.at).toBe("email");
    // What the server names comes first.
    expect(problemOf(failure("email_taken", "password"), { inputs, about })?.at).toBe("password");
    expect(problemOf(failure("conflict"), { inputs, about })?.at).toBe("form");
  });

  it("says that the server cannot be reached", () => {
    expect(problemOf(new TypeError("Failed to fetch"), words)).toEqual({
      at: "form",
      message: "Could not reach the server. Check your connection and try again.",
    });
  });

  it("says how long to wait after too many attempts, whatever the form calls that", () => {
    const own = { rate_limited: "never shown" };
    expect(problemOf(failure("rate_limited", null, 30), { inputs, own })).toEqual({
      at: "form",
      message: "Too many attempts. Wait 30 seconds, then try again.",
    });
  });
});
