/** Things that are done one after the other where they are about the same, and side by side where they are not. */
export class Turns {
  readonly #queues = new Map<string, Promise<void>>();

  /** Does it once everything is done that was asked for before about any of these. */
  take(about: readonly string[], act: () => Promise<void>): Promise<void> {
    const before = about.flatMap((one) => this.#queues.get(one) ?? []);
    const turn = Promise.all(before)
      .then(act)
      .finally(() => {
        for (const one of about) {
          if (this.#queues.get(one) === turn) this.#queues.delete(one);
        }
      });
    for (const one of about) this.#queues.set(one, turn);
    return turn;
  }

  /** Settles once nothing is left to do. */
  async settled(): Promise<void> {
    while (this.#queues.size > 0) await Promise.allSettled(this.#queues.values());
  }
}
