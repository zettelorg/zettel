import { describe, expect, it } from "vitest";

import { testTime } from "@/test/ids";

import { sayLinkChange } from "./link-change";
import type { PublicLinkSettings } from "./types";

const day = testTime("2027-01-31T22:59:59Z");
const press: PublicLinkSettings = { name: "Press", shows: "page", ends_at: day };

describe("what is said of a change to a public link", () => {
  it.each([
    [{ name: "Radio" }, { name: "Radio", expected_name: "Press" }],
    [{ name: null }, { name: "", expected_name: "Press" }],
    [{ shows: "page_and_below" }, { shows: "page_and_below", expected_shows: "page" }],
    [{ ends_at: null }, { ends_at: "never", expected_ends_at: day }],
  ] as const)("is only what is another one now: %j", (changed, said) => {
    expect(sayLinkChange(press, { ...press, ...changed })).toEqual(said);
  });

  it("is nothing for a link that is as it was", () => {
    expect(sayLinkChange(press, { ...press })).toBeNull();
  });
});
