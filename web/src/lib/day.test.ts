import { expect, it } from "vitest";

import { dayHere } from "./day";

it("writes the day where the person is, and not the one in UTC", () => {
  expect(dayHere(new Date(2027, 0, 5, 23, 59))).toBe("2027-01-05");
  expect(dayHere(new Date(2026, 11, 31, 0, 1))).toBe("2026-12-31");
});
