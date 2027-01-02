import { createHash } from "node:crypto";

/** A model that says what texts mean, for the browser tests: two texts are as near as they have words together. */
export const MEANING = "made-up-meaning";

/** What any model knows of the world: enough for the questions with which the server tries one. */
const KNOWN = [
  "boiler heating furnace",
  "mountains hiking cabin",
  "sourdough loaf bread baking",
  "backups deleted directory offsite",
  "allotment soil frost planted",
  "onboarding colleague company",
  "grandmother granny hospital medicine",
  "mattress sore wake",
  "budget courses estimate deadline",
  "moving address couch",
  "quiet loud music",
  "holiday holidaymakers visitors animals",
  "release outage schema",
  "swim water adult",
  "automobile vehicle",
];

/** They are in every text, and say nothing. */
const COMMON = new Set(
  "what when where which with from that this they them then than does have will would could should your about into only until after before there their were been also some more most must such".split(
    " ",
  ),
);

function words(text: string): string[] {
  const all = text.toLowerCase().split(/[^\p{L}\p{N}]+/u);
  return all.filter((word) => word.length > 3 && !COMMON.has(word)).map((word) => word.slice(0, 5));
}

const meanings = new Map(
  KNOWN.flatMap((same) => words(same).map((word) => [word, words(same)[0]])),
);

function numbers(text: string): number[] {
  const sum = new Array<number>(256).fill(0);
  sum[0] = 0.01;
  for (const word of words(text)) {
    for (let at = 0; at < sum.length; at += 32) {
      const hash = createHash("sha256")
        .update(`${meanings.get(word) ?? word} ${at}`)
        .digest();
      hash.forEach((byte, n) => {
        sum[at + n] = (sum[at + n] ?? 0) + byte - 127.5;
      });
    }
  }
  return sum;
}

/** The answer to a request for `/v1/embeddings`, and the texts that were in it. */
export function embed(body: string): { texts: string[]; answer: string } {
  const parsed: unknown = JSON.parse(body);
  const input = typeof parsed === "object" && parsed !== null && "input" in parsed && parsed.input;
  const texts = Array.isArray(input) ? input.filter((it) => typeof it === "string") : [];
  const data = texts.map((text, index) => ({ index, embedding: numbers(text) }));
  return { texts, answer: JSON.stringify({ data }) };
}
