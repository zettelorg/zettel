import { expect, it } from "vitest";

import { clearTimers } from "@/test/rest";

import { runModel } from "./model";
import { closeClientsAfterEach } from "./pair";
import { type ModelStep, sequences, type Setting, type Syncs, type Walk } from "./sequences";
import { Stage } from "./stage";

closeClientsAfterEach();

/**
 * Two people, three lines, and everything that they can do in so many steps. After each step the page
 * has to show the letters that are there by what the two have done, and the same with other letters if
 * two of the lines say the same. A few steps guard every run of the tests. For all of them, in `web/`,
 * one of eight processes:
 *
 *   VITE_MODEL_STEPS=6 VITE_MODEL_PARTS=8 VITE_MODEL_PART=0 pnpm vitest run src/editor/fuzz/model \
 *     --silent=false
 *
 * Of all sequences of six steps two show something else with equal lines. Each of the two people deletes
 * one of these, joins the other one to the line above, and turns that into code. Their lines have one
 * name and say the same then, so one stays.
 *
 * VITE_MODEL_SYNCS  `each`: everybody hears of everything at once. `anywhere`: between any two steps,
 *                   and it counts for none. Without it a sync is a step like any other.
 */
const env = new Map<string, unknown>(Object.entries(import.meta.env));
const setting = (name: string): string | null => {
  const value = env.get(`VITE_MODEL_${name}`);
  return typeof value === "string" ? value : null;
};

const SYNCS = ["counted", "each", "anywhere"] as const satisfies readonly Syncs[];
const isLong = setting("STEPS") !== null;

const chosen: Omit<Walk, "syncs"> = {
  length: Number(setting("STEPS") ?? 3),
  part: Number(setting("PART") ?? 0),
  of: Number(setting("PARTS") ?? 1),
};

const settings: Record<string, Setting> = {
  "all on the second line": {
    line: 1,
    deletes: "line",
    acts: ["type", "delete", "move", "turn", "join", "undo", "redo"],
  },
  "on the first line, and words of the last one deleted": {
    line: 0,
    deletes: "last words",
    acts: ["type", "delete", "move", "turn", "split", "undo", "redo"],
  },
};

const say = (steps: readonly ModelStep[]): string =>
  steps.map((step) => (step === "sync" ? step : `${step.person} ${step.act}`)).join(", ");

interface Wrong {
  count: number;
  first: string;
}

/** Every kind of thing that goes wrong, with the first sequence and the pages after its steps. */
async function findWrong(what: Setting, walk: Walk) {
  const found = new Map<string, Wrong>();
  const stage = new Stage();
  const all = sequences(what, walk);
  let [runs, doubles, unanswered] = [0, 0, 0];
  for (let next = all.next(); !next.done;) {
    if (runs % 200 === 0) {
      await new Promise((resolve) => setTimeout(resolve, 0));
      clearTimers();
    }
    const steps = next.value;
    const { end, wrong, hasDoubles, isUnanswered, pages } = runModel(
      stage,
      [...steps, "sync"],
      what,
    );
    runs += 1;
    if (hasDoubles) doubles += 1;
    if (isUnanswered) unanswered += 1;
    if (wrong.length > 0) {
      const kind = [...new Set(wrong.map((one) => one.replace(/ \w$/, "")))].join(", ");
      const first = [say(steps), ...pages].join("\n\t   ");
      const known = found.get(kind) ?? { count: 0, first };
      found.set(kind, { ...known, count: known.count + 1 });
    }
    next = all.next(end < steps.length ? end : Infinity);
  }
  return { runs, doubles, unanswered, found };
}

const cases = Object.keys(settings).flatMap((name) =>
  SYNCS.filter((syncs) => !isLong || syncs === (setting("SYNCS") ?? "counted")).map((syncs) => ({
    name,
    syncs,
  })),
);

it.each(cases)("$name, syncs $syncs", { timeout: 36_000_000 }, async ({ name, syncs }) => {
  const what = settings[name];
  if (!what) throw new Error(`There is no setting ${name}`);
  const walk = { ...chosen, length: isLong || syncs !== "anywhere" ? chosen.length : 2, syncs };
  const { runs, doubles, unanswered, found } = await findWrong(what, walk);
  const lines = [...found].map(([kind, { count, first }]) => `${count}\t${kind}\n\t${first}`);
  if (isLong) {
    const part = `part ${walk.part} of ${walk.of}`;
    const head = `## ${name}: ${walk.length} steps, syncs ${syncs}, ${part}: ${runs} sequences`;
    console.log(
      [
        `${head}, ${doubles} with a text twice, ${found.size} kinds wrong`,
        `${unanswered}\tan undo or a redo that did nothing, as its block was gone`,
        ...lines,
      ].join("\n"),
    );
  }
  expect(lines).toEqual([]);
});

it("divides the sequences among processes without leaving one out", () => {
  const [what] = Object.values(settings);
  if (!what) throw new Error("There are settings");
  const all = (part: number, of: number) =>
    [...sequences(what, { length: 4, syncs: "counted", part, of })].map(say);
  const parts = Array.from({ length: 5 }, (_, part) => all(part, 5));
  expect(parts.flat().toSorted()).toEqual(all(0, 1).toSorted());
});
