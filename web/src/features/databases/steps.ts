import type { ChangeRows, ChangeValues, NamedValue, PageId, PageWas, RowWas } from "@/api/types";

import type { Step } from "./history";
import type { Requests } from "./requests";

/** What the server has answered about a page. */
export interface Landed {
  title?: string;
  values?: readonly NamedValue[];
}

/** Who hears what an undo has changed. */
export interface Hears {
  landed: (page: PageId, answer: Landed) => void;
  changed: (pages: readonly PageId[]) => void;
}

/**
 * How each change is taken back: its `was`, as it is, to the route that gave it. The answer to that has a `was` again, which
 * is how to do it once more.
 */
export class Steps {
  readonly #requests: Requests;
  readonly #hears: Hears;

  constructor(requests: Requests, hears: Hears) {
    this.#requests = requests;
    this.#hears = hears;
  }

  title(page: PageId, was: PageWas, what: string): Step {
    return {
      what,
      run: async () => {
        const { title, was: back } = await this.#requests.edit(page, was);
        this.#hears.landed(page, { title });
        return back === undefined ? null : this.title(page, back, what);
      },
    };
  }

  values(page: PageId, was: ChangeValues, what: string): Step {
    return {
      what,
      run: async () => {
        const { values, was: back } = await this.#requests.change(page, was);
        this.#hears.landed(page, { values });
        return back === undefined ? null : this.values(page, back, what);
      },
    };
  }

  rows(was: ChangeRows, what: string): Step {
    return {
      what,
      run: async () => {
        const { rows, was: back } = await this.#requests.changeMany(was);
        for (const { id, values } of rows) this.#hears.landed(id, { values });
        return back === undefined ? null : this.rows(back, what);
      },
    };
  }

  place(page: PageId, was: RowWas, what: string): Step {
    return {
      what,
      run: async () => {
        const { values, was: back } = await this.#requests.move(page, was);
        this.#hears.landed(page, { values });
        return back === undefined ? null : this.place(page, back, what);
      },
    };
  }

  trash(page: PageId, what: string): Step {
    return {
      what,
      run: async () => {
        await this.#requests.trash(page);
        this.#hears.changed([page]);
        return this.#restore(page, what);
      },
    };
  }

  #restore(page: PageId, what: string): Step {
    return {
      what,
      run: async () => {
        await this.#requests.restore(page);
        this.#hears.changed([page]);
        return this.trash(page, what);
      },
    };
  }

  /** Several that were done as one, taken back as one, the last of them first. */
  together(steps: readonly Step[], what: string): Step {
    return {
      what,
      run: async () => {
        const back: Step[] = [];
        for (const step of [...steps].reverse()) {
          const one = await step.run();
          if (one !== null) back.push(one);
        }
        return back.length === 0 ? null : this.together(back, what);
      },
    };
  }
}
