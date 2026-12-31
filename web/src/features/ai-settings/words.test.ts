import { expect, it } from "vitest";

import { aModel } from "./testing";
import { readsWords } from "./words";

it("says of a model that reads little what that means", () => {
  const reads = (context_tokens: number | null) => readsWords(aModel("small", { context_tokens }));
  expect(reads(4096)).toBe("4,096 tokens, too few for most questions");
  expect(reads(32_768)).toBe("32,768 tokens");
  expect(reads(null)).toBe("Not known");
});
