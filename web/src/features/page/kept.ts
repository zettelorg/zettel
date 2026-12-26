/** What can be kept: something that says when it has come to rest, and when that may have changed. */
export interface Settles {
  settled(): boolean;
  subscribe(listener: () => void): () => void;
}

interface Entry<Session> {
  session: Session;
  /** How many screens show it. */
  holders: number;
}

/**
 * Keeps one session for each thing that is worked on, such as the title of a page, from the
 * moment a screen first asks for it until nobody shows it any more **and** it has come to rest:
 * nothing typed that is not saved, nothing on its way.
 *
 * A screen comes and goes, and what was typed on it must not go with it. Kept here, a session
 * outlives its screen for as long as it has something to finish, and a screen that comes back
 * meanwhile finds it and goes on from it, instead of starting a second one that knows nothing of
 * the first and could save an older text over a newer one.
 */
export class Kept<Session extends Settles> {
  readonly #entries = new Map<string, Entry<Session>>();

  /** The session of `key`: the one that is kept, or a new one from `make`. */
  get(key: string, make: () => Session): Session {
    this.#sweep();
    const kept = this.#entries.get(key);
    if (kept !== undefined) return kept.session;
    const session = make();
    this.#entries.set(key, { session, holders: 0 });
    return session;
  }

  /**
   * A screen shows `session`, until the result is called. From then on the session is kept only
   * until it has settled.
   */
  hold(key: string, session: Session): () => void {
    const kept = this.#entries.get(key);
    const entry = kept?.session === session ? kept : { session, holders: 0 };
    this.#entries.set(key, entry);
    entry.holders += 1;
    let held = true;
    return () => {
      if (!held) return;
      held = false;
      entry.holders -= 1;
      this.#dropWhenSettled(key, entry);
    };
  }

  /** Every session that is kept, shown or not. */
  all(): Session[] {
    return [...this.#entries.values()].map(({ session }) => session);
  }

  /** Keeps none of them any longer: for when the person they belong to is gone from this tab. */
  clear(): void {
    this.#entries.clear();
  }

  /** How many sessions are kept: for tests, and for whoever wonders what is still unfinished. */
  get size(): number {
    return this.#entries.size;
  }

  #dropWhenSettled(key: string, entry: Entry<Session>): void {
    const drop = () => {
      if (entry.holders > 0) return true;
      if (!entry.session.settled()) return false;
      if (this.#entries.get(key) === entry) this.#entries.delete(key);
      return true;
    };
    if (drop()) return;
    const stop = entry.session.subscribe(() => {
      if (drop()) stop();
    });
  }

  /** Drops what was made for a screen that never came to show it. */
  #sweep(): void {
    for (const [key, { session, holders }] of this.#entries) {
      if (holders === 0 && session.settled()) this.#entries.delete(key);
    }
  }
}
