import { type MixName, type Operation, OPERATION_MIXES } from "./operations";
import { Rng } from "./rng";
import type { SeedBlock } from "./seed";

export type Step =
  | { type: "operation"; client: number; operation: Operation }
  | { type: "deliver"; pick: number }
  | { type: "connection"; client: number }
  /** Delivers everything, and compares what everybody has. */
  | { type: "settle"; seed: number };

/** A whole run, as data: the same trace always does the same. */
export interface Trace {
  seed: number;
  mix: MixName;
  clientIds: number[];
  blocks: SeedBlock[];
  steps: Step[];
}

const FIRST_LETTER = 0x4e00;
const FIRST_EMOJI = 0x1f300;

/**
 * Characters that are used only once, now and then an emoji, which takes two units. Those of the page
 * and those typed later never meet.
 */
export function characters(from: "page" | "typing"): (length: number) => string {
  let next = from === "page" ? 0 : 1000;
  return (length) => {
    const codes = Array.from({ length }, () => {
      next += 1;
      return next + (next % 5 === 0 ? FIRST_EMOJI : FIRST_LETTER);
    });
    return String.fromCodePoint(...codes);
  };
}

/** Everything `characters` makes. */
export const TRACKED = /[\u4e00-\u9fff\u{1f300}-\u{1ffff}]/gu;

function randomBlocks(rng: Rng, mix: MixName): SeedBlock[] {
  const newText = characters("page");
  let above = -1;
  const blocks = Array.from({ length: 3 + rng.int(4) }, (_, index) => {
    above = Math.min(rng.int(3), above + 1);
    return { id: `b${index}`, indent: above, text: newText(rng.int(5)) };
  });
  const table = { id: "table", indent: 0, text: newText(4), table: true };
  return mix === "tables" ? [table, ...blocks] : blocks;
}

function* randomSteps(rng: Rng, clients: number, mix: MixName, length: number): Generator<Step> {
  const delivery = rng.pick([0, 0.2, 0.5, 0.8]);
  for (let i = 0; i < length; i++) {
    const client = rng.int(clients);
    const name = rng.weighted(OPERATION_MIXES[mix]);
    const operation = { name, line: rng.next(), offset: rng.next(), extra: rng.next() };
    yield { type: "operation", client, operation };
    while (rng.chance(delivery)) yield { type: "deliver", pick: rng.next() };
    if (rng.chance(0.06)) yield { type: "connection", client: rng.int(clients) };
    if (rng.chance(0.08)) yield { type: "settle", seed: rng.int(1 << 30) };
  }
}

/** Two or three people, `length` operations. */
export function generateTrace(seed: number, mix: MixName, length: number): Trace {
  const rng = new Rng(seed);
  const clients = 2 + (seed % 2);
  return {
    seed,
    mix,
    clientIds: Array.from({ length: clients }, (_, index) => 1000 + index + 10 * rng.int(1000)),
    blocks: randomBlocks(rng, mix),
    steps: [...randomSteps(rng, clients, mix, length)],
  };
}
