import { describe, expect, it } from "vitest";

import { fitted, onOneLine, PAGE_TITLE_MAX } from "./single-line";

describe("text for a field of one line", () => {
  it("gets a space for everything that breaks a line or jumps", () => {
    expect(onOneLine("Plan\tfor\r\nthe\nyear\u2028now\u2029then\u000bx\u000cy")).toBe(
      "Plan for  the year now then x y",
    );
  });

  it("loses what cannot be seen and the server refuses: direction overrides and other controls", () => {
    expect(onOneLine("Pl\u202ean\u2066 B\u2069\u0000\u0007\u009f")).toBe("Plan B");
  });

  it("keeps what the server takes: joiners, marks that say which way a word reads, emoji", () => {
    const fine = "\u{1f469}\u200d\u{1f4bb} caf\u00e9 \u200fשלום\u200e \u00a0x";
    expect(onOneLine(fine)).toBe(fine);
  });
});

describe("text that has to fit", () => {
  it("is as it is while it fits, counted in characters and not in the units of a string", () => {
    expect(fitted("Plan", 500)).toEqual({ text: "Plan", cut: 0 });
    const families = "\u{1f468}".repeat(500);
    expect(families.length).toBe(1000);
    expect(fitted(families, 500)).toEqual({ text: families, cut: 0 });
  });

  it("is cut at the limit, and says by how many characters", () => {
    expect(fitted("x".repeat(4390), PAGE_TITLE_MAX)).toEqual({ text: "x".repeat(500), cut: 3890 });
    expect(fitted(`${"\u{1f468}".repeat(500)}ab`, 500).cut).toBe(2);
  });

  it("is never cut inside a character", () => {
    const { text } = fitted(`${"x".repeat(499)}\u{1f468}\u{1f468}`, 500);
    expect(text).toBe(`${"x".repeat(499)}\u{1f468}`);
  });
});
