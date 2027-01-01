import { canBeSelected, movedBy } from "./answer";
import type { Row } from "./rows";
import type { Target } from "./view";

/**
 * Keys that were pressed before the rows for what was typed are there. The rows of an earlier text
 * can look just like those that are to come, so nobody sees that there is something to wait for:
 * the keys wait instead, and do then what they would have done. The next change of the text
 * forgets them.
 */
export class EarlyKeys {
  /** Arrow keys, in their order. */
  #steps: number[] = [];
  #enter: Target | null = null;
  /** The arrow keys led to a row that was not on screen when they were pressed. */
  #unseen = false;

  forget(): void {
    this.#steps = [];
    this.#enter = null;
  }

  /** Whoever chooses a row is not waiting for another one. */
  forgetEnter(): void {
    this.#enter = null;
  }

  move(by: number): void {
    this.#steps.push(by);
    this.#enter = null;
  }

  enter(target: Target): void {
    this.#enter = target;
  }

  /**
   * Where the arrow keys lead from `selected` among `rows`. They wait on while there are no rows and
   * `more` may come. Where nothing was found there is nothing to go through, and they are forgotten.
   */
  walk(rows: readonly Row[], selected: Row["key"] | null, more: boolean): Row["key"] | null {
    const there = rows.filter(canBeSelected);
    if (there.length === 0 && more) return selected;
    const steps = this.#steps;
    this.#steps = [];
    this.#unseen = there.length > 0 && steps.length > 0;
    return steps.reduce<Row["key"] | null>((at, by) => movedBy(there, at, by), selected);
  }

  /**
   * The Enter that waited, for the row that is selected now. None for an action that changes
   * something where the arrow keys led to it: nobody has seen it.
   */
  takeEnter(row: Row | undefined): Target | null {
    const target = this.#enter;
    this.#enter = null;
    const changes = row?.kind === "action" && row.action.effect !== "opens";
    return this.#unseen && changes ? null : target;
  }
}
