import { expect, it } from "vitest";

import { WIRE_LIMITS } from "../src/api/limits.ts";
import { MAX_SOURCE } from "../src/ui/shown/formula/formulas.ts";

it("the server makes code of exactly the formulas that the page does not draw", () => {
  expect(MAX_SOURCE).toBe(WIRE_LIMITS.formula_chars);
});
