import { wasRefused } from "@/api/outcome";
import { seen } from "@/api/seen";
import type {
  ChangeRows,
  ChangeValues,
  NamedValue,
  PageId,
  PagesWere,
  PageWas,
  RowWas,
} from "@/api/types";

import { inParts } from "./desk-parts";
import { ran, type Ran, type Step, tried } from "./history";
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
  /** The row is at another place again, also for whoever is in it. */
  placed: (page: PageId) => void;
}

/** What one request says of one property, out of what it says of several. */
const about = <Said>(said: Record<string, Said> | undefined, id: string) => {
  const one = said?.[id];
  return one === undefined ? undefined : { [id]: one };
};

/** The same change as smaller ones: a row by itself, and of one row a value by itself. */
function smaller({ rows }: ChangeRows): ChangeRows[] {
  const [row] = rows;
  if (row === undefined || rows.length > 1) return rows.map((one) => ({ rows: [one] }));
  const { page_id, values, add, remove, expected } = row;
  const ids = new Set([values, add, remove].flatMap((said) => Object.keys(said ?? {})));
  return [...ids].map((id) => {
    const parts = {
      values: about(values, id),
      add: about(add, id),
      remove: about(remove, id),
      expected: about(expected, id),
    };
    const said = Object.entries(parts).filter(([, one]) => one !== undefined);
    return { rows: [{ page_id, ...Object.fromEntries(said) }] };
  });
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
        return ran(back === undefined ? null : this.title(page, back, what));
      },
    };
  }

  values(page: PageId, was: ChangeValues, what: string): Step {
    return {
      what,
      run: async () => {
        const { values, was: back } = await this.#requests.change(page, seen(was));
        this.#hears.landed(page, { values });
        return ran(back === undefined ? null : this.values(page, back, what));
      },
    };
  }

  /** Many values as one. If somebody has changed one of them since, the others are taken back all the same. */
  rows(was: ChangeRows, what: string): Step {
    return {
      what,
      run: async () => {
        try {
          const { rows, was: back } = await this.#requests.changeMany({ rows: was.rows.map(seen) });
          for (const { id, values } of rows) this.#hears.landed(id, { values });
          return ran(back === undefined ? null : this.rows(back, what));
        } catch (error) {
          const parts = smaller(was);
          if (!wasRefused(error) || parts.length < 2) throw error;
          const steps = parts.map((part) => this.rows(part, what));
          return this.together(steps, what).run();
        }
      },
    };
  }

  place(page: PageId, was: RowWas, what: string): Step {
    return {
      what,
      run: async () => {
        const { values, was: back } = await this.#requests.move(page, seen(was));
        this.#hears.landed(page, { values });
        this.#hears.placed(page);
        return ran(back === undefined ? null : this.place(page, back, what));
      },
    };
  }

  /**
   * Rows that were moved together. Those that stood together go back together. `null` if nobody knows where they stood, as
   * when the answer to the move got lost: that one cannot be taken back.
   */
  places(was: readonly PagesWere[], what: string): Step | null {
    const back = ({ page_ids, ...place }: PagesWere): Step => ({
      what,
      run: async () => {
        const { was: once } = await this.#requests.moveBack({ page_ids, ...place });
        this.#hears.changed(page_ids);
        for (const page of page_ids) this.#hears.placed(page);
        return ran(this.places(once, what));
      },
    });
    const [only, ...others] = was;
    if (only === undefined) return null;
    return others.length === 0 ? back(only) : this.together(was.map(back), what);
  }

  /** Puts rows in the trash. */
  trash(pages: readonly PageId[], what: string): Step {
    const parts = inParts(pages);
    if (parts.length > 1) {
      return this.together(
        parts.map((part) => this.trash(part, what)),
        what,
      );
    }
    return {
      what,
      run: async () => {
        await this.#requests.trash(pages);
        this.#hears.changed(pages);
        return ran(this.#restore(pages, what));
      },
    };
  }

  #restore(pages: readonly PageId[], what: string): Step {
    return {
      what,
      run: async () => {
        await this.#requests.restore(pages);
        this.#hears.changed(pages);
        return ran(this.trash(pages, what));
      },
    };
  }

  /** Several that were done as one, taken back as one, the last of them first. */
  together(steps: readonly Step[], what: string): Step {
    return {
      what,
      run: async (): Promise<Ran> => {
        const left = [...steps];
        const back: Step[] = [];
        let failed: unknown = null;
        for (let step = left.pop(); step !== undefined; step = left.pop()) {
          const now = await tried(step);
          if (now.back !== null) back.push(now.back);
          failed ??= now.error;
          if (now.rest === null) continue;
          // The server is away. Whatever is left can be tried again.
          left.push(now.rest);
          break;
        }
        const again = (all: Step[]) => (all.length === 0 ? null : this.together(all, what));
        return { back: again(back), rest: again(left), error: failed };
      },
    };
  }
}

/** What was done at one moment: one change, or several as one. */
export class Group {
  readonly at: number;
  /** What several are called together. `null` for one change. */
  readonly what: string | null;
  /** What each of several leaves to be undone comes in here, until the last one is there. */
  readonly steps: Step[] = [];
  /** Rows that were made. */
  readonly made: PageId[] = [];
  isOpen: boolean;

  constructor(at: number, what: string | null = null) {
    this.at = at;
    this.what = what;
    this.isOpen = what !== null;
  }
}
