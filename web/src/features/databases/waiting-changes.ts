import type { Database, View, ViewId } from "@/api/types";

/** What becomes of a view, said of the one that there is by then. */
export type ViewChange<Said> = (now: View) => Said;

interface Waiting {
  view: ViewId;
  change: ViewChange<Partial<View>>;
  /** Whether the rows are drawn like that already. Otherwise only its own setting says so. */
  isShown: boolean;
}

const changed = (view: View, changes: readonly Waiting[]): View =>
  changes.reduce((now, one) => (one.view === view.id ? { ...now, ...one.change(now) } : now), view);

/**
 * The changes to one database that somebody has made and that the server has not answered. They go one after the other, and each is
 * made of what the one before has left: so of two quick presses neither brings back what the other one took away. Whatever is
 * read of the database meanwhile does not have them yet, and they are shown on top of it.
 */
export class WaitingChanges {
  #waiting: readonly Waiting[] = [];
  #last: Promise<unknown> = Promise.resolve();
  readonly #heard = new Set<() => void>();

  readonly subscribe = (heard: () => void) => {
    this.#heard.add(heard);
    return () => void this.#heard.delete(heard);
  };
  readonly view = () => this.#waiting;

  /** Sends one once those before it have been answered, however that was. */
  turn<Answer>(send: () => Promise<Answer>): Promise<Answer> {
    const answer = this.#last.then(send);
    this.#last = answer.catch(() => null);
    return answer;
  }

  /** Shows a change until the function that it returns is called. */
  add(change: Waiting): () => void {
    this.#say([...this.#waiting, change]);
    return () => this.#say(this.#waiting.filter((one) => one !== change));
  }

  #say(waiting: readonly Waiting[]): void {
    this.#waiting = waiting;
    for (const heard of this.#heard) heard();
  }

  /** The database as it is drawn. */
  static shownIn(database: Database, waiting: readonly Waiting[]): Database {
    const shown = waiting.filter(({ isShown }) => isShown);
    if (shown.length === 0) return database;
    return { ...database, views: database.views.map((view) => changed(view, shown)) };
  }

  /** A view with everything that was asked for it. */
  static askedOf(view: View, waiting: readonly Waiting[]): View {
    return waiting.some((one) => one.view === view.id) ? changed(view, waiting) : view;
  }
}
