import { afterAll, describe, expect, it } from "vitest";

import { clearTimers } from "@/test/rest";

import { describeWorld, shrink } from "./explain";
import { Shuffle } from "./network";
import { changedByRoundTrip } from "./roundTrip";
import { AfterCommit, type Trouble } from "./socket/afterCommit";
import type { MixName } from "./operations";
import { generateTrace, plainTrace, type Trace } from "./trace";
import { type Failure, type MakeNetwork, isSerious, runTrace } from "./world";

/**
 * Random edits by two or three people at once. A few traces guard every run of the tests. For many,
 * in `web/`:
 *
 *   VITE_FUZZ_TRACES=5000 VITE_FUZZ_SEED=1 pnpm vitest run src/editor/fuzz --silent=false
 *
 * VITE_FUZZ_VARIANTS  names from `variants`, with commas; without it all of them
 * VITE_FUZZ_MIX       all, nesting, arranging, tables, undoing, bursts, holding, copying or sentences
 * VITE_FUZZ_LENGTH    operations per trace
 * VITE_FUZZ_SHRINK    set: prints the shortest trace with the same failure, step by step
 */
const troubles: Record<string, Trouble> = {
  afterCommitCrash: { crashes: true },
  afterCommitOutage: { crashes: true, outages: true },
  reloadPutBack: { reloads: true },
  forgetPutBack: { forgets: true },
  allPutBack: { crashes: true, outages: true, reloads: true, forgets: true },
};

const shuffle: MakeNetwork = (clients) => new Shuffle(clients);

const variants = new Map<string, MakeNetwork>([
  ...Object.entries(troubles).map(([name, trouble]): [string, MakeNetwork] => [
    name,
    (clients, page) => new AfterCommit(clients, page, trouble),
  ]),
  ["shuffle", shuffle],
]);

const env = new Map<string, unknown>(Object.entries(import.meta.env));

const setting = (name: string): string | null => {
  const value = env.get(`VITE_FUZZ_${name}`);
  return typeof value === "string" ? value : null;
};

const isLong = setting("TRACES") !== null;
const TRACES = Number(setting("TRACES") ?? 60);
const FIRST_SEED = Number(setting("SEED") ?? 1);
const LENGTH = Number(setting("LENGTH") ?? 14);
const NAMES = setting("VARIANTS")?.split(",") ?? [...variants.keys()];
const MIXES: readonly MixName[] = [
  "all",
  "nesting",
  "arranging",
  "tables",
  "undoing",
  "bursts",
  "holding",
  "copying",
  "sentences",
];

/** Every mix in a long run. In a short one only for the variant with the most trouble. */
function mixesFor(name: string): readonly MixName[] {
  const chosen = MIXES.filter((mix) => mix === setting("MIX"));
  if (chosen.length > 0) return chosen;
  return isLong || name === "allPutBack" ? MIXES : ["all"];
}

/** One kind of failure, in how many traces it came, and the first of them. */
interface Finding {
  failure: Failure;
  traces: number;
  seed: number;
  example: Trace;
}

/** Their timers hold them: until they have run, and until nobody has a note of them any more. */
async function freeEditors(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
  clearTimers();
}

async function findFailures(makeNetwork: MakeNetwork, mix: MixName): Promise<Finding[]> {
  const findings = new Map<string, Finding>();
  for (let seed = FIRST_SEED; seed < FIRST_SEED + TRACES; seed++) {
    if (seed % 20 === 0) await freeEditors();
    const trace = generateTrace(seed, mix, LENGTH);
    const failures = runTrace(makeNetwork, trace);
    const kinds = new Map(
      failures.map((failure) => [`${failure.class} ${failure.cause}`, failure]),
    );
    for (const [kind, failure] of kinds) {
      const known = findings.get(kind) ?? { traces: 0, seed, example: trace };
      findings.set(kind, { ...known, failure, traces: known.traces + 1 });
    }
  }
  return [...findings.values()].toSorted((a, b) => b.traces - a.traces);
}

function report(name: string, makeNetwork: MakeNetwork, findings: readonly Finding[]): string[] {
  return [
    `## ${name}: ${TRACES} traces from seed ${FIRST_SEED}`,
    ...findings.flatMap(({ failure, traces, seed, example }) => [
      `${traces}\t${failure.class}: ${failure.cause}\tseed ${seed}`,
      ...(setting("SHRINK") === null
        ? []
        : describeWorld(makeNetwork, shrink(makeNetwork, example, failure)).map(
            (line) => `\t${line}`,
          )),
    ]),
  ];
}

/**
 * Traces of 40 operations that failed once, or fail without one part of the editor. Most are too rare
 * to be met in a short run.
 */
const KNOWN: readonly (readonly [why: string, variant: string, mix: MixName, seed: number])[] = [
  ["anchors that an undo crossed", "afterCommitCrash", "undoing", 303_794],
  ["anchors that an undo crossed, again", "afterCommitCrash", "undoing", 328_090],
  ["an undo that takes text of others along", "afterCommitCrash", "undoing", 304_313],
  ["a redo that takes text of others along", "afterCommitCrash", "undoing", 301_667],
  ["the last copy of a text", "afterCommitCrash", "undoing", 300_873],
  ["the last copy of a part of a text", "afterCommitCrash", "undoing", 100_468],
  ["a block that Yjs has cleared", "afterCommitCrash", "undoing", 5718],
  ["a redo of text that was put back", "afterCommitCrash", "undoing", 47_983],
  ["a redo of what somebody else has moved on", "afterCommitOutage", "bursts", 7_102_997],
  ["the same again", "afterCommitOutage", "bursts", 7_106_338],
  ["italics of text that was put back", "allPutBack", "bursts", 7_205_227],
  ["two blocks of one name", "afterCommitCrash", "undoing", 125_428],
];

/** The same for traces with lines that say the same, and with edits where the caret is. */
const KNOWN_VARIED: typeof KNOWN = [
  ["a caret behind the end of a page that is being repaired", "allPutBack", "bursts", 31_010_367],
  [
    "a text of one that says the same as that of another one",
    "afterCommitCrash",
    "copying",
    31_040_123,
  ],
];

describe("people editing at the same time lose nothing", () => {
  const lines: string[] = [];
  const cases = NAMES.flatMap((name) => {
    const makeNetwork = variants.get(name);
    if (!makeNetwork) throw new Error(`There is no variant ${name}`);
    return mixesFor(name).map((mix) => ({ name, mix, makeNetwork }));
  });

  it.each(cases)("$name, $mix", { timeout: 3_600_000 }, async ({ name, mix, makeNetwork }) => {
    const findings = await findFailures(makeNetwork, mix);
    const described = report(`${name}, ${mix}`, makeNetwork, findings);
    lines.push(...described);
    const serious = findings.filter(({ failure }) => isSerious(failure));
    if (serious.length > 0) expect.fail(described.join("\n"));
  });

  // In the rest that is all the same: `isLong` runs look for what gets lost.
  it.each(["undoing", "tables", "bursts"] as const)(
    "an undo and its redo leave all the text there is, %s",
    { timeout: 3_600_000 },
    async (mix) => {
      const changed: string[] = [];
      for (let seed = FIRST_SEED; seed < FIRST_SEED + TRACES; seed++) {
        if (seed % 20 === 0) await freeEditors();
        const trace = generateTrace(seed, mix, 6);
        const found = changedByRoundTrip(shuffle, trace);
        changed.push(...found.map((one) => `${seed}: ${one}`));
      }
      if (isLong)
        lines.push(`## round trips, ${mix}: ${TRACES} from seed ${FIRST_SEED}`, ...changed);
      expect(changed).toEqual([]);
    },
  );

  it.each(KNOWN)("%s", (_why, name, mix, seed) => {
    const makeNetwork = variants.get(name);
    if (!makeNetwork) throw new Error(`There is no variant ${name}`);
    const length = mix === "bursts" ? 45 : 40;
    const failures = runTrace(makeNetwork, plainTrace(seed, mix, length));
    expect(failures.filter(isSerious)).toEqual([]);
  });

  it.each(KNOWN_VARIED)("%s", (_why, name, mix, seed) => {
    const makeNetwork = variants.get(name);
    if (!makeNetwork) throw new Error(`There is no variant ${name}`);
    const failures = runTrace(makeNetwork, generateTrace(seed, mix, 45));
    expect(failures.filter(isSerious)).toEqual([]);
  });

  afterAll(() => {
    if (isLong) console.log(lines.join("\n"));
  });
});
