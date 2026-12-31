import { expect, it } from "vitest";

import { titleOf } from "./ask";

it("a conversation is called by the first words of its question, on one line", () => {
  expect(titleOf("  When is\n the  rent due? ")).toBe("When is the rent due?");
  const long = titleOf("rent ".repeat(40));
  expect(long.length).toBeLessThanOrEqual(81);
  expect(long.endsWith("rent…")).toBe(true);
  // No sign is cut in half.
  expect(titleOf("👩‍👩‍👧".repeat(60))).not.toMatch(/\uD83D$/u);
});
