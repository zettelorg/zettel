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

/**
 * What the person has done to a database, to be taken back in the order that it was done. Each step is the `was` of an
 * answer: the server refuses it if somebody has made something else of it since, and then it is gone. A step whose
 * answer got lost stays, and so does what is left of one with several parts. What is still on its way is waited
 * for first: it is the last thing that the person did.
 */
export class History {
  readonly #settled: () => Promise<void>;
  #done: Step[] = [];
  #undone: Step[] = [];
  #last: Promise<unknown> = Promise.resolve();
  /** The step that was tried last and got no answer. */
  #lost: Step | null = null;

  constructor(settled: () => Promise<void> = () => Promise.resolve()) {
    this.#settled = settled;
  }

  /** Something new was done. What was taken back before cannot come again after it. */
  add(step: Step): void {
    this.#undone = [];
    this.#done = [...this.#done, step].slice(-MOST);
  }

  /** Takes back the last step, or this one, wherever it is by now. */
  undo(which: Step | null = null): Promise<Undone> {
    return this.#next(
      () => this.#done,
      (step) => (this.#undone = [...this.#undone, step]),
      which,
    );
  }

  redo(): Promise<Undone> {
    return this.#next(
      () => this.#undone,
      (step) => (this.#done = [...this.#done, step]),
    );
  }

  /** One after the other, because each step stands on what the one before it has left. */
  #next(
    from: () => Step[],
    keep: (step: Step) => void,
    which: Step | null = null,
  ): Promise<Undone> {
    const undone = this.#last.then(async (): Promise<Undone> => {
      await this.#settled();
      const steps = from();
      const step = which === null ? steps.at(-1) : steps.find((one) => one === which);
      if (step === undefined) return { is: "nothing" };
      const wasLost = this.#lost === step;
      const { back, rest, error } = await tried(step);
      steps.splice(steps.indexOf(step), 1, ...(rest === null ? [] : [rest]));
      if (back !== null) keep(back);
      this.#lost = rest;
      return undoneOf(step.what, { back, rest, error }, wasLost);
    });
    this.#last = undone;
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
