import { expect, it } from "vitest";

import { limits } from "@/api/limits";
import { MAX_SOURCE } from "@/ui/shown/formula/formulas";

it("the server makes code of exactly the formulas that the page does not draw", () => {
  expect(MAX_SOURCE).toBe(limits.formula_chars);
});
