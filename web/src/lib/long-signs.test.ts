import { expect, it } from "vitest";

import { hasLongSigns, LONG_RUN } from "./long-signs";

it("leaves the code that people write as it is", () => {
  expect(hasLongSigns("if (a != b && c >= 2) return x => x ?? y;\n".repeat(400))).toBe(false);
  expect(hasLongSigns(`+${"-".repeat(120)}+\n`.repeat(200))).toBe(false);
  expect(hasLongSigns("")).toBe(false);
  expect(hasLongSigns("a".repeat(20_000))).toBe(false);
});

it("finds a run of that length wherever it is, and no shorter one", () => {
  for (let before = 0; before <= 2 * LONG_RUN; before += 7) {
    const code = (run: number) => `${"a".repeat(before)} ${"-=<>!#".repeat(run)} b`;
    const whole = Math.floor(LONG_RUN / 6);
    expect(hasLongSigns(code(whole))).toBe(false);
    expect(hasLongSigns(code(whole + 1))).toBe(true);
    expect(hasLongSigns(`${"- ".repeat(before)}${"=".repeat(LONG_RUN)}`)).toBe(true);
    expect(hasLongSigns(`${"- ".repeat(before)}${"=".repeat(LONG_RUN - 1)} =`)).toBe(false);
  }
});
