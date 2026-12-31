import { asPageTitle } from "@/api/single-line";
import type { PageId } from "@/api/types";
import { type CellChange, sayCells, sayRow, valueIn } from "@/api/values";
import { type Change, type ColumnId, TITLE } from "@/features/properties";

import { byPage, textOf } from "./desk-parts";
import type { Step } from "./history";
import type { Requests } from "./requests";
import { asWords } from "./rows/sheet";
import type { Landed, Steps } from "./steps";

const cellsOf = (changes: readonly Change[]): CellChange[] =>
  changes.flatMap(({ column, ...cell }) =>
    column === TITLE ? [] : [{ ...cell, property: column }],
  );

/** Sends changes of rows that have a page, each as the route that is for it, and says how to take it back. */
export class Sender {
  readonly #requests: Requests;
  readonly #steps: Steps;
  readonly #landed: (page: PageId, answer: Landed) => void;

  constructor(requests: Requests, steps: Steps, landed: (page: PageId, answer: Landed) => void) {
    this.#requests = requests;
    this.#steps = steps;
    this.#landed = landed;
  }

  /** Changes that go as one request: a title alone, or values of one row or of several. */
  send(changes: readonly Change[], what: string): Promise<Step | null> {
    const [first] = changes;
    if (first === undefined) return Promise.resolve(null);
    if (first.column === TITLE) return this.#rename(first, what);
    return changes.every(({ page }) => page === first.page)
      ? this.#change(first.page, changes, what)
      : this.#changeRows(changes, what);
  }

  /** What is in a cell now. */
  async look(page: PageId, column: ColumnId) {
    if (column === TITLE) {
      const { title } = await this.#requests.page(page);
      this.#landed(page, { title });
      return asWords(title);
    }
    const { items } = await this.#requests.values(page);
    const values = items.map(({ id: property_id, name, value }) => ({ property_id, name, value }));
    this.#landed(page, { values });
    return valueIn(values, column);
  }

  async #change(page: PageId, changes: readonly Change[], what: string): Promise<Step | null> {
    const { values, was } = await this.#requests.change(page, sayCells(cellsOf(changes)));
    this.#landed(page, { values });
    return was === undefined ? null : this.#steps.values(page, was, what);
  }

  async #rename(change: Change, what: string): Promise<Step | null> {
    const { page, base } = change;
    const { title, was } = await this.#requests.edit(page, {
      title: asPageTitle(textOf(change)),
      expected_titles: [base?.kind === "text" ? base.text : ""],
    });
    this.#landed(page, { title });
    return was === undefined ? null : this.#steps.title(page, was, what);
  }

  async #changeRows(changes: readonly Change[], what: string): Promise<Step | null> {
    const rows = [...byPage(changes)].map(([page, cells]) =>
      sayRow(page, sayCells(cellsOf(cells))),
    );
    const answer = await this.#requests.changeMany({ rows });
    for (const { id, values } of answer.rows) this.#landed(id, { values });
    return answer.was === undefined ? null : this.#steps.rows(answer.was, what);
  }
}
