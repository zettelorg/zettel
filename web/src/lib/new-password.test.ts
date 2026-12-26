import { describe, expect, it } from "vitest";

import { newPasswordProblem } from "./new-password";

describe("a new password", () => {
  it.each([
    ["", "Choose a password."],
    ["123456789", "This one has 9."],
    ["1234567890", null],
    // Ten characters, twenty UTF-16 units.
    ["😀".repeat(10), null],
    ["😀".repeat(9), "This one has 9."],
    ["x".repeat(200), null],
    ["x".repeat(201), "This one has 201. Use at most 200."],
  ])("%j: %j", (password, problem) => {
    expect(newPasswordProblem(password)).toBe(problem);
  });
});
