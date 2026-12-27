export const PEOPLE = ["ana", "bob"] as const;
export type Person = (typeof PEOPLE)[number];

export type Edit = "type" | "delete" | "move" | "turn" | "join" | "split";
export type Revert = "undo" | "redo";
export type Act = Edit | Revert;

export type ModelStep = { person: Person; act: Act } | "sync";

/** On which line everything happens, and what a deletion takes: that line, or the words of the last. */
export interface Setting {
  line: number;
  deletes: "line" | "last words";
  acts: readonly Act[];
}

/** One of several parts of all the work, to be done by a process of its own. */
export interface Part {
  part: number;
  of: number;
}

/**
 * `counted`: a sync is a step like any other. `each`: after everything that somebody does, so that it is
 * no step. `anywhere`: between any two things that somebody does, and no step either.
 */
export type Syncs = "counted" | "each" | "anywhere";

export interface Walk extends Part {
  length: number;
  syncs: Syncs;
}

interface Tree {
  nexts: ModelStep[][];
  walk: Walk;
}

function treeOf(acts: readonly Act[], walk: Walk): Tree {
  const all: ModelStep[] = PEOPLE.flatMap((person) => acts.map((act) => ({ person, act })));
  const ways: Record<Syncs, (step: ModelStep) => ModelStep[][]> = {
    counted: (step) => [[step]],
    each: (step) => [[step, "sync"]],
    anywhere: (step) => [[step], ["sync", step]],
  };
  const nexts = all.flatMap(ways[walk.syncs]);
  return { nexts: walk.syncs === "counted" ? [...nexts, ["sync"]] : nexts, walk };
}

/** Between two syncs nobody knows of the other, so Ana's steps come first there. */
function isIdle(last: ModelStep | undefined, [next]: readonly ModelStep[]): boolean {
  if (last === undefined || last === "sync") return next === "sync";
  if (next === undefined || next === "sync") return false;
  return last.person === "bob" && next.person === "ana";
}

/** `place`: which of all beginnings it is. So every part leaves out the same ones. */
function* extend(
  tree: Tree,
  steps: ModelStep[],
  count: number,
  place: number,
): Generator<ModelStep[], number, number | undefined> {
  const { nexts, walk } = tree;
  if (count === Math.min(3, walk.length) && place % walk.of !== walk.part) return Infinity;
  if (count === walk.length) return (yield steps) ?? Infinity;
  for (const [index, next] of nexts.entries()) {
    if (isIdle(steps.at(-1), next)) continue;
    const end = yield* extend(tree, [...steps, ...next], count + 1, place * nexts.length + index);
    if (end < steps.length) return end;
  }
  return Infinity;
}

/**
 * All sequences of so many steps that say something. The caller tells at which step a sequence stopped
 * making sense, and those that begin with the same are left out.
 */
export function* sequences(
  { acts }: Setting,
  walk: Walk,
): Generator<ModelStep[], void, number | undefined> {
  yield* extend(treeOf(acts, walk), [], 0, 0);
}
