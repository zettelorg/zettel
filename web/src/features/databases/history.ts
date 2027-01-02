import { wasRefused } from "@/api/outcome";

/** What is left once a step was taken back, or was tried. */
export interface Ran {
  /** How to do it once more. `null`: nothing was changed. */
  back: Step | null;
  /** What of it could not be asked of the server, and can be tried again. */
  rest: Step | null;
  /** Why some of it is as it was: the server refused it, or did not answer. */
  error: unknown;
}

/** Something that was done and can be taken back: `run` does, and says how to do it once more. It fails if nothing was changed. */
export interface Step {
  /** What it was, as in "Undo: Status of Order seeds". */
  what: string;
  run: () => Promise<Ran>;
}

export const ran = (back: Step | null): Ran => ({ back, rest: null, error: null });

/** How far back it goes. */
const MOST = 100;

/** What became of an undo. */
export type Undone =
  | { is: "nothing" }
  | { is: "done"; what: string }
  /** Some of it was changed back, and some was not. */
  | { is: "partly"; what: string; error: unknown }
  /** Somebody has changed it since, or, after a try that got no answer, that one was made. It cannot be taken back any more. */
  | { is: "failed"; what: string; error: unknown; wasLost: boolean }
  /** No answer came. It can be tried again. */
  | { is: "lost"; what: string };

/** A step, and when the person did it. The answers do not come in that order. */
interface Done {
  at: number;
  step: Step;
}

/**
 * What the person has done to a database, to be taken back in the order in which they did it. Each step is the `was` of an
 * answer: the server refuses it if somebody has made something else of it since, and then it is gone. A step whose
 * answer got lost stays, and so does what is left of one with several parts. What is still on its way is waited
 * for first: it is the last thing that the person did.
 */
export class History {
  readonly #settled: () => Promise<void>;
  /** The latest is the last one. */
  #done: readonly Done[] = [];
  #undone: readonly Done[] = [];
  #clock = 0;
  #last: Promise<unknown> = Promise.resolve();
  /** The step that was tried last and got no answer. */
  #lost: Step | null = null;

  constructor(settled: () => Promise<void> = () => Promise.resolve()) {
    this.#settled = settled;
  }

  /** This moment, for `add`: whoever does something takes it down before the server is asked. */
  now(): number {
    this.#clock += 1;
    return this.#clock;
  }

  /** Something new was done. What was taken back before cannot come again after it. */
  add(step: Step, at = this.now()): void {
    this.#undone = [];
    this.#put({ at, step });
  }

  #put(one: Done): void {
    this.#done = [...this.#done, one].sort((a, b) => a.at - b.at).slice(-MOST);
  }

  /** Takes back the last step, or this one, wherever it is by now. */
  undo(which: Step | null = null): Promise<Undone> {
    // Whatever is done from now on is not meant, although it can be there first.
    const asked = this.now();
    return this.#inTurn(async () => {
      const one = this.#done.findLast(({ at, step }) =>
        which === null ? at < asked : step === which,
      );
      if (one === undefined) return { is: "nothing" };
      const { back, rest, undone } = await this.#run(one);
      this.#done = this.#done.flatMap((other) => (other !== one ? [other] : rest));
      const isLast = this.#done.every(({ at }) => at < asked);
      if (isLast) this.#undone = [...this.#undone, ...back];
      return undone;
    });
  }

  redo(): Promise<Undone> {
    return this.#inTurn(async () => {
      const one = this.#undone.at(-1);
      if (one === undefined) return { is: "nothing" };
      const { back, rest, undone } = await this.#run(one);
      this.#undone = this.#undone.flatMap((other) => (other !== one ? [other] : rest));
      for (const again of back) this.#put(again);
      return undone;
    });
  }

  async #run({ at, step }: Done) {
    const wasLost = this.#lost === step;
    const ended = await tried(step);
    const { back, rest } = ended;
    this.#lost = rest;
    const of = (one: Step | null): Done[] => (one === null ? [] : [{ at, step: one }]);
    return {
      back: of(back),
      rest: of(rest),
      undone: undoneOf(step.what, ended, wasLost),
    };
  }

  /** One after the other, because each step stands on what the one before it has left. */
  #inTurn(act: () => Promise<Undone>): Promise<Undone> {
    const undone = this.#last.then(async () => {
      await this.#settled();
      return act();
    });
    // Whatever becomes of one, the next has its turn.
    this.#last = undone.catch(() => undefined);
    return undone;
  }
}

/** Runs a step. One that got no answer is still to be done, and one that was refused never is. */
export async function tried(step: Step): Promise<Ran> {
  try {
    return await step.run();
  } catch (error) {
    return { back: null, rest: wasRefused(error) ? null : step, error };
  }
}

function undoneOf(what: string, { back, rest, error }: Ran, wasLost: boolean): Undone {
  if (error === null) return { is: "done", what };
  if (back !== null) return { is: "partly", what, error };
  return rest === null ? { is: "failed", what, error, wasLost } : { is: "lost", what };
}
