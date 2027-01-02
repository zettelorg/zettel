import { onErase } from "@/lib/erasers";

import type { ValueWrites } from "./writes";

/** Whatever was asked for and is not on the screen by then is not drawn any more. */
const DRAWN_BY_MS = 10_000;

/**
 * What keeps values outlives its screen: a request that was sent goes on when somebody opens another page, and what it says
 * is there when they come back. So a screen asks here for the one of its page, and gets the one it had while
 * that still holds something.
 */
export class Living<T extends { writes: Pick<ValueWrites, "isIdle" | "close"> }> {
  readonly #all = new Map<string, T>();
  /** Those that somebody has just been given and does not look at yet. React can take a while to draw what it has asked for. */
  readonly #given = new Map<T, ReturnType<typeof setTimeout>>();
  /** How many look at each now: a page can show several. */
  readonly #held = new Map<T, number>();

  of(name: string, make: () => T): T {
    for (const [other, one] of this.#all) {
      if (this.#given.has(one) || this.#held.has(one) || !one.writes.isIdle()) continue;
      one.writes.close();
      this.#all.delete(other);
    }
    const here = this.#all.get(name) ?? make();
    if (this.#all.size === 0) onErase(() => this.#all.clear());
    this.#all.set(name, here);
    clearTimeout(this.#given.get(here));
    this.#given.set(
      here,
      setTimeout(() => this.#given.delete(here), DRAWN_BY_MS),
    );
    return here;
  }

  /** Somebody looks at it, until the result is called. */
  hold(one: T): () => void {
    clearTimeout(this.#given.get(one));
    this.#given.delete(one);
    this.#held.set(one, (this.#held.get(one) ?? 0) + 1);
    return () => {
      const left = (this.#held.get(one) ?? 1) - 1;
      if (left === 0) this.#held.delete(one);
      else this.#held.set(one, left);
    };
  }
}
