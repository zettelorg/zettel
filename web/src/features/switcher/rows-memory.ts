import { initialRows, lastRows, type LastRows, type RowsEvent } from "./last-rows";
import type { List } from "./list";
import type { Row } from "./rows";
import type { Clock } from "./view";

/** The rows on screen as `lastRows` keeps them, with the clock that it asks for. */
export class RowsMemory {
  readonly #clock: Clock;
  readonly #onTick: () => void;
  #stop: (() => void) | null = null;
  now: LastRows<Row> = initialRows();

  constructor(clock: Clock, onTick: () => void) {
    this.#clock = clock;
    this.#onTick = onTick;
  }

  apply(event: RowsEvent<Row>): void {
    this.now = lastRows(this.now, event);
    this.forget();
    const { wakeAt } = this.now;
    if (wakeAt === null) return;
    this.#stop = this.#clock.after(Math.max(0, wakeAt - this.#clock.now()), () => {
      this.apply({ type: "tick", at: this.#clock.now() });
      this.#onTick();
    });
  }

  /** The list for what is typed now, as far as it is there. */
  listed({ rows, found, waiting }: Pick<List, "rows" | "found" | "waiting">): void {
    if (found) this.apply({ type: "found", rows });
    // While the server still looks, it is too early to say that nothing was found.
    else if (waiting) this.apply({ type: "waiting" });
    else this.apply({ type: "none", at: this.#clock.now() });
  }

  /** The clock is not waited for any more. */
  forget(): void {
    this.#stop?.();
    this.#stop = null;
  }
}
