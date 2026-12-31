/** Something that was done and can be taken back: `run` does, and says how to do it once more. */
export interface Step {
  /** What it was, as in "Undo: Status of Order seeds". */
  what: string;
  run: () => Promise<Step | null>;
}

/** How far back it goes. */
const MOST = 100;

/** What became of an undo. */
export type Undone =
  | { is: "nothing" }
  | { is: "done"; what: string }
  | { is: "failed"; what: string; error: unknown };

/**
 * What the person has done to a database, to be taken back in the order that it was done. Each step is the `was` of an
 * answer: the server refuses it if somebody has made something else of it since, and then it is gone.
 */
export class History {
  readonly #done: Step[] = [];
  #undone: Step[] = [];
  #last: Promise<unknown> = Promise.resolve();

  /** Something new was done. What was taken back before cannot come again after it. */
  add(step: Step): void {
    this.#undone = [];
    this.#done.push(step);
    if (this.#done.length > MOST) this.#done.shift();
  }

  undo(): Promise<Undone> {
    return this.#next(
      () => this.#done.pop(),
      (step) => this.#undone.push(step),
    );
  }

  redo(): Promise<Undone> {
    return this.#next(
      () => this.#undone.pop(),
      (step) => this.#done.push(step),
    );
  }

  /** One after the other, because each step stands on what the one before it has left. */
  #next(take: () => Step | undefined, keep: (step: Step) => void): Promise<Undone> {
    const run = async (): Promise<Undone> => {
      const step = take();
      if (step === undefined) return { is: "nothing" };
      try {
        const back = await step.run();
        if (back !== null) keep(back);
        return { is: "done", what: step.what };
      } catch (error) {
        return { is: "failed", what: step.what, error };
      }
    };
    const undone = this.#last.then(run);
    this.#last = undone;
    return undone;
  }
}
