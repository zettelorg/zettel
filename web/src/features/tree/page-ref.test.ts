import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { pageIdOf, pagePath, pageRef } from "./page-ref";

const id = testId("PageId", 0xabc);
const hex = "0190000000007000800000000000" + "0abc";

describe("pageRef", () => {
  it.each([
    { title: "Save acknowledgements", ref: `save-acknowledgements-${hex}` },
    { title: "  What's new in 2027?  ", ref: `what-s-new-in-2027-${hex}` },
    { title: "Überblick über Ähren", ref: `überblick-über-ähren-${hex}` },
    { title: "خطة المشروع", ref: `خطة-المشروع-${hex}` },
    { title: "", ref: hex },
    { title: "?!", ref: hex },
    { title: "a/b\\c..%2F", ref: `a-b-c-2f-${hex}` },
  ])("names the page $title in its address", ({ title, ref }) => {
    expect(pageRef({ id, title })).toBe(ref);
    expect(pageIdOf(ref)).toBe(id);
  });

  it("cuts a long title short, and never ends on a hyphen", () => {
    const ref = pageRef({ id, title: `${"word ".repeat(11)}tail and more` });
    expect(ref).toBe(`${"word-".repeat(11)}tail-${hex}`);
  });
});

describe("pageIdOf", () => {
  it("reads only the last 32 characters, so an old title in the address still leads to the page", () => {
    expect(pageIdOf(`any-old-title-${hex}`)).toBe(id);
    expect(pageIdOf(hex.toUpperCase())).toBe(id);
  });

  it.each(["", "page", hex.slice(1), `${hex.slice(0, 31)}g`, `${hex.slice(0, 31)}-`])(
    "reads no page from %j",
    (ref) => {
      expect(pageIdOf(ref)).toBeNull();
    },
  );
});

describe("pagePath", () => {
  it("is the address the router gives the page", () => {
    expect(pagePath("family", { id, title: "Plan" })).toBe(`/w/family/p/plan-${hex}`);
    expect(pagePath("family", { id, title: "Über uns" })).toBe(
      `/w/family/p/${encodeURIComponent("über-uns")}-${hex}`,
    );
  });
});
