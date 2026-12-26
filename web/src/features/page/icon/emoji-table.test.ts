import emojis from "emojibase-data/en/data.json";
import messages from "emojibase-data/en/messages.json";
import { describe, expect, it } from "vitest";

import { readTable, supportedOnly, writeTable } from "./emoji-table";
import table from "./emoji.tsv?raw";

describe("the table of emoji", () => {
  // `pnpm exec vitest run src/features/page/icon -u` writes it anew after the package changed.
  it("is what the package of this version holds, cut down to what the picker reads", async () => {
    await expect(writeTable(emojis, messages)).toMatchFileSnapshot("./emoji.tsv");
  });

  it("reads back as the picker's data", () => {
    const data = readTable(table);
    expect(data.locale).toBe("en");
    expect(data.categories[0]).toEqual({ index: 0, label: "Smileys & emotion" });
    expect(data.categories.map(({ label }) => label)).not.toContain("Components");
    expect(data.skinTones.medium).toBe("medium skin tone");
    expect(data.emojis.length).toBeGreaterThan(1800);
    const [first] = data.emojis;
    expect(first).toMatchObject({ emoji: "😀", category: 0, version: 1, label: "Grinning face" });
    expect(first?.tags).toEqual(expect.arrayContaining(["happy", "smile"]));
    expect(first).not.toHaveProperty("skins");
    const wave = data.emojis.find(({ emoji }) => emoji === "👋");
    expect(wave?.skins).toEqual({
      light: "👋🏻",
      "medium-light": "👋🏼",
      medium: "👋🏽",
      "medium-dark": "👋🏾",
      dark: "👋🏿",
    });
  });

  it("holds every emoji once, each in a category that is listed", () => {
    const data = readTable(table);
    const listed = new Set(data.categories.map(({ index }) => index));
    expect(new Set(data.emojis.map(({ emoji }) => emoji)).size).toBe(data.emojis.length);
    expect(data.emojis.every(({ category }) => listed.has(category))).toBe(true);
  });

  it("leaves out what this device cannot draw, by the newest emoji it can", () => {
    const data = readTable(table);
    const newest = Math.max(...data.emojis.map(({ version }) => version));
    expect(supportedOnly(data, () => true).emojis).toHaveLength(data.emojis.length);
    const old = supportedOnly(data, (emoji) => {
      const version = data.emojis.find((one) => one.emoji === emoji)?.version ?? 0;
      return version <= 13;
    });
    expect(Math.max(...old.emojis.map(({ version }) => version))).toBe(13);
    expect(old.emojis.length).toBeLessThan(data.emojis.length);
    expect(newest).toBeGreaterThan(13);
    // A device that draws nothing, or cannot say: everything is offered.
    expect(supportedOnly(data, () => false).emojis).toHaveLength(data.emojis.length);
  });
});
