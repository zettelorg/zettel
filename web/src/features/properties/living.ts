import { onErase } from "@/lib/erasers";

import type { ValueWrites } from "./writes";

/**
 * What keeps values outlives its screen: a request that was sent goes on when somebody opens another page, and what it says
 * is there when they come back. So a screen asks here for the one of its page, and gets the one it had while
 * that still holds something.
 */
export class Living<T extends { writes: Pick<ValueWrites, "isIdle" | "close"> }> {
  readonly #all = new Map<string, T>();

  of(name: string, make: () => T): T {
    for (const [other, one] of this.#all) {
      if (!one.writes.isIdle()) continue;
      one.writes.close();
      this.#all.delete(other);
    }
    const here = this.#all.get(name) ?? make();
    if (this.#all.size === 0) onErase(() => this.#all.clear());
    this.#all.set(name, here);
    return here;
  }
}
