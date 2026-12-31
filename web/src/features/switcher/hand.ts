/**
 * Whether somebody has a hand on the list: the pointer on a row, or an arrow key pressed since the
 * last letter. A row that is found by its title gets a line of the page's text once the server has
 * answered, and is taller then: the rows below it move. That is no harm to somebody who still
 * types, and a wrong page for somebody who is about to click.
 */
export class Hand {
  #on: "pointer" | "keys" | null = null;
  /** The question that rows were last asked about, and what the answer was. */
  #said: { question: string; mayGrow: boolean } | null = null;

  /** The pointer is on a row. Nobody hears when it leaves, so it stays there until the list is closed. */
  pointed(): void {
    this.#on = "pointer";
  }

  moved(): void {
    this.#on ??= "keys";
  }

  /** The person types, and has no hand on a row then, unless the pointer rests there. */
  typed(): void {
    if (this.#on === "keys") this.#on = null;
  }

  closed(): void {
    this.#on = null;
    this.#said = null;
  }

  /**
   * Whether the rows may grow with the answer to `question`. It is decided once, when that answer
   * comes: rows that have their lines keep them, whoever takes hold of the list later.
   */
  mayGrow(question: string): boolean {
    if (this.#said?.question !== question) {
      this.#said = { question, mayGrow: this.#on === null };
    }
    return this.#said.mayGrow;
  }
}
