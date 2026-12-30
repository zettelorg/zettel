import { type MixName, type Operation, OPERATION_MIXES, type OperationName } from "./operations";
import { Rng } from "./rng";
import type { SeedBlock } from "./seed";
import { EQUAL_LINES } from "./tally";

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
  /** Whether some of the characters that people type have an accent. */
  hasAccents?: boolean;
}

const FIRST_LETTER = 0x4e00;
const FIRST_EMOJI = 0x1f300;

/** An accent that is written behind its letter. Both together are one character to whoever reads it. */
export const ACCENT = "\u0301";

/**
 * Characters that are used only once, now and then an emoji, which takes two units, or one with an
 * accent. Those of the page and those typed later never meet.
 */
export function characters(
  from: "page" | "typing",
  { hasAccents = false } = {},
): (length: number) => string {
  let next = from === "page" ? 0 : 1000;
  return (length) => {
    const all = Array.from({ length }, () => {
      next += 1;
      const char = String.fromCodePoint(next + (next % 5 === 0 ? FIRST_EMOJI : FIRST_LETTER));
      return hasAccents && next % 3 === 0 ? `${char}${ACCENT}` : char;
    });
    return all.join("");
  };
}

/** Everything `characters` makes. */
export const TRACKED = /[\u4e00-\u9fff\u{1f300}-\u{1ffff}]/gu;

/** The letters in a text that have lost their accent, or got one that is not theirs. */
export function tornIn(text: string, hasAccents: boolean): string[] {
  const all = text.matchAll(/([\u4e00-\u9fff\u{1f300}-\u{1ffff}])?(\u0301?)/gu);
  return Array.from(all).flatMap(([whole, letter = "", accent]) => {
    const code = letter.codePointAt(0) ?? 0;
    const number = code - (code >= FIRST_EMOJI ? FIRST_EMOJI : FIRST_LETTER);
    const wanted = hasAccents && letter !== "" && number > 1000 && number % 3 === 0;
    return wanted === (accent === ACCENT) ? [] : [whole];
  });
}

function randomBlocks(rng: Rng, mix: MixName): SeedBlock[] {
  const newText = characters("page");
  let above = -1;
  const blocks = Array.from({ length: 3 + rng.int(4) }, (_, index) => {
    above = Math.min(rng.int(3), above + 1);
    const length = mix === "sentences" ? 8 + rng.int(12) : rng.int(5);
    return { id: `b${index}`, indent: above, text: newText(length) };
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

/**
 * Three people who undo and redo several steps at a time, with many interruptions, so that their pages
 * and the server put the same text back.
 */
function* burstSteps(rng: Rng, length: number): Generator<Step> {
  const delivery = rng.pick([0.1, 0.3, 0.6]);
  let left = length;
  function* operate(client: number, name: OperationName): Generator<Step> {
    left -= 1;
    const operation = { name, line: rng.next(), offset: rng.next(), extra: rng.next() };
    yield { type: "operation", client, operation };
    while (rng.chance(delivery)) yield { type: "deliver", pick: rng.next() };
    if (rng.chance(0.1)) yield { type: "connection", client: rng.int(3) };
    if (rng.chance(0.04)) yield { type: "settle", seed: rng.int(1 << 30) };
  }
  while (left > 0) {
    const client = rng.int(3);
    if (!rng.chance(0.16)) {
      yield* operate(client, rng.weighted(OPERATION_MIXES.bursts));
      continue;
    }
    const undone = 1 + rng.int(5);
    const redone = rng.int(undone + 1);
    const again = rng.int(3);
    for (let i = 0; i < undone; i++) yield* operate(client, "undo");
    for (let i = 0; i < redone; i++) yield* operate(client, "redo");
    for (let i = 0; i < again; i++) yield* operate(client, "undo");
  }
}

/**
 * Lines that say the same, as in a checklist, and people who type a text once more that is there.
 * Operations so close to each other that they are undone together, and such that are done wherever the
 * caret has got to.
 */
function vary(trace: Trace, rng: Rng): Trace {
  const quick = rng.pick([0, 0, 0.3, 0.6]);
  const isCopying = trace.mix === "copying";
  const hasEqualLines = rng.chance(0.4) || isCopying;
  const more = new Rng(trace.seed ^ 0x3c6ef372);
  const here = more.pick([0, 0.3, 0.7]);
  const blocks = trace.blocks.map((block) => {
    if (!hasEqualLines || (rng.chance(0.3) && !isCopying)) return block;
    const line = rng.pick(EQUAL_LINES);
    return { ...block, text: block.table === true ? line.repeat(2).slice(0, 4) : line };
  });
  const steps = trace.steps.map((step): Step => {
    if (step.type !== "operation") return step;
    const { operation } = step;
    const isAgain = operation.name === "type" && hasEqualLines && more.chance(0.4);
    const name = isAgain ? "typeAgain" : operation.name;
    const isHere = more.chance(here);
    return { ...step, operation: { ...operation, name, isHere, isQuick: rng.chance(quick) } };
  });
  return { ...trace, blocks, steps, hasAccents: rng.chance(0.4) };
}

/** Two or three people, `length` operations. */
export function generateTrace(seed: number, mix: MixName, length: number): Trace {
  return vary(plainTrace(seed, mix, length), new Rng(seed ^ 0x2f6e2b15));
}

/** One in which every character is another one, and every operation is undone on its own. */
export function plainTrace(seed: number, mix: MixName, length: number): Trace {
  const isBurst = mix === "bursts";
  const start = isBurst ? seed * 2 + 1 : seed;
  const rng = new Rng(start);
  const clients = 2 + (start % 2);
  const clientIds = Array.from(
    { length: clients },
    (_, index) => 1000 + index + 10 * rng.int(1000),
  );
  const blocks = randomBlocks(rng, mix);
  const steps = isBurst
    ? burstSteps(new Rng(seed ^ 0x5bd1e995), length)
    : randomSteps(rng, clients, mix, length);
  return { seed: start, mix, clientIds, blocks, steps: [...steps] };
}
