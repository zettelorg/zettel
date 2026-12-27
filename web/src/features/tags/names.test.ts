import { describe, expect, it } from "vitest";

import { tagColors } from "@/ui";

import { alike, colorFor, nameOf, sameName, tooLong } from "./names";

describe("the name of a tag as it is typed", () => {
  it("loses the white space around it, and is null when nothing is left", () => {
    expect(nameOf("  Recipes ")).toBe("Recipes");
    expect(nameOf("   ")).toBeNull();
    expect(nameOf("")).toBeNull();
  });

  it("is one line: what was pasted over several is joined by spaces", () => {
    expect(nameOf("to\nread\tlater")).toBe("to read later");
  });

  it("is composed, as the server keeps names, so that it finds the tag that is there", () => {
    const decomposed = "Cafe\u0301";
    expect(nameOf(decomposed)).toBe("Caf\u00e9");
    expect(sameName(decomposed, "caf\u00e9")).toBe(true);
  });

  it("is the same as another whatever the case", () => {
    expect(sameName("Recipes", "recipes")).toBe(true);
    expect(sameName("Recipes", "Recipe")).toBe(false);
  });

  it("is the same whichever sigma ends a Greek word, as the server has it", () => {
    // What the keyboard gives, and what a capital sigma becomes at the end of a word.
    expect(sameName("οδοσ", "ΟΔΟΣ")).toBe(true);
    expect(sameName("οδος", "οδοσ")).toBe(true);
  });

  it("is like another that differs only in how capitals are written, which is not the same", () => {
    expect(sameName("Straße", "STRASSE")).toBe(false);
    expect(alike("Straße", "STRASSE")).toBe(true);
    expect(alike("Straße", "Strasbourg")).toBe(false);
  });

  it("is too long over 100 characters, counted as the server counts them", () => {
    expect(tooLong("a".repeat(100))).toBe(false);
    expect(tooLong("a".repeat(101))).toBe(true);
    // One character each, though two units in a string.
    expect(tooLong("\u{1F33F}".repeat(100))).toBe(false);
  });
});

describe("the colour of a new tag", () => {
  it("is the same for the same name, whatever its case", () => {
    expect(colorFor("Recipes")).toBe(colorFor("recipes"));
    expect(tagColors).toContain(colorFor("Recipes"));
  });

  it("is not one colour for every name", () => {
    const names = ["work", "home", "ideas", "to read", "garden", "travel", "music", "tax"];
    expect(new Set(names.map(colorFor)).size).toBeGreaterThan(2);
  });
});
