import type { EmojiData } from "frimousse";

/**
 * The emoji a page can have as its icon, as a table of text: `emoji.tsv`. The package that knows
 * them all ships three times what a picker reads, and more than a chunk may weigh, so the table
 * holds only that: one emoji a line with its category, the version of Emoji it came with, its name,
 * the words it is found by, and its five skin tones. `emoji-table.test.ts` fails when the table is
 * not what the package of the pinned version makes.
 */

const tones = ["light", "medium-light", "medium", "medium-dark", "dark"] as const;
type Tone = (typeof tones)[number];

/** The parts of the package's data the table is made from. */
interface SourceEmoji {
  emoji: string;
  label: string;
  version: number;
  group?: number | undefined;
  tags?: string[] | undefined;
  skins?: { emoji: string; tone?: number | number[] | undefined }[] | undefined;
}

interface SourceMessages {
  groups: { key: string; message: string; order: number }[];
  skinTones: { key: string; message: string }[];
}

/** Not for a person to pick: the skin tones and hair styles other emoji are put together from. */
const PARTS = "component";

const capitalised = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

function skinsOf({ skins = [] }: SourceEmoji): string {
  // One tone each, lightest first. An emoji of two people also has every mix, which no picker offers.
  const single = skins.filter(({ tone }) => typeof tone === "number");
  const byTone = single.toSorted((a, b) => Number(a.tone) - Number(b.tone));
  return byTone.length === tones.length ? byTone.map(({ emoji }) => emoji).join(" ") : "";
}

/** The table for these emoji, as the file holds it. */
export function writeTable(emojis: readonly SourceEmoji[], messages: SourceMessages): string {
  const parts = messages.groups.find(({ key }) => key === PARTS)?.order;
  const groups = messages.groups
    .filter(({ key }) => key !== PARTS)
    .map(({ order, message }) => ["group", order, capitalised(message)].join("\t"));
  const skinTones = messages.skinTones.map(({ key, message }) => ["tone", key, message].join("\t"));
  const rows = emojis
    .filter(({ group }) => group !== undefined && group !== parts)
    .map((one) =>
      [
        one.emoji,
        one.group,
        one.version,
        capitalised(one.label),
        (one.tags ?? []).join(" "),
        skinsOf(one),
      ].join("\t"),
    );
  return `${[...groups, ...skinTones, ...rows].join("\n")}\n`;
}

function skinsIn(text: string): Record<Tone, string> | undefined {
  const [light, mediumLight, medium, mediumDark, dark] = text.split(" ");
  if (light === undefined || mediumLight === undefined || medium === undefined) return undefined;
  if (mediumDark === undefined || dark === undefined) return undefined;
  return { light, "medium-light": mediumLight, medium, "medium-dark": mediumDark, dark };
}

/** One emoji as the picker reads it, from the fields of its line. */
function emojiIn(fields: readonly string[]): EmojiData["emojis"][number] {
  const [emoji = "", category = "", version = "", label = "", tags = "", skins = ""] = fields;
  return {
    emoji,
    category: Number(category),
    version: Number(version),
    label,
    tags: tags === "" ? [] : tags.split(" "),
    ...(skins !== "" && { skins: skinsIn(skins) }),
  };
}

/** Takes one line of the table into `data`: a category, the name of a skin tone, or an emoji. */
function readLine(data: EmojiData, line: string): void {
  const fields = line.split("\t");
  const [first = "", second = "", third = ""] = fields;
  if (first === "") return;
  if (first === "group") {
    data.categories.push({ index: Number(second), label: third });
    return;
  }
  if (first !== "tone") {
    data.emojis.push(emojiIn(fields));
    return;
  }
  const tone = tones.find((one) => one === second);
  if (tone !== undefined) data.skinTones[tone] = third;
}

/** The picker's data, from the text of the table. */
export function readTable(text: string): EmojiData {
  const data: EmojiData = {
    locale: "en",
    emojis: [],
    categories: [],
    skinTones: { light: "", "medium-light": "", medium: "", "medium-dark": "", dark: "" },
  };
  for (const line of text.split("\n")) readLine(data, line);
  return data;
}

/**
 * The data without the emoji that came after the newest one this device draws: those would show
 * as empty boxes. `draws` says whether one emoji is drawn. A device that seems to draw none cannot
 * be asked, and gets them all.
 */
export function supportedOnly(data: EmojiData, draws: (emoji: string) => boolean): EmojiData {
  const firstOf = new Map<number, string>();
  for (const { version, emoji } of data.emojis) {
    if (!firstOf.has(version)) firstOf.set(version, emoji);
  }
  const versions = [...firstOf.keys()].toSorted((a, b) => b - a);
  const newest = versions.find((version) => draws(firstOf.get(version) ?? ""));
  if (newest === undefined || newest === versions[0]) return data;
  return { ...data, emojis: data.emojis.filter(({ version }) => version <= newest) };
}
