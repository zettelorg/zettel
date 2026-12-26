import { createStore, type Store } from "./store";

/** How far the fetching is. `retrying`: it failed, and somebody asked once more. */
export type Fetched<Parts> =
  | { is: "unasked" | "fetching" | "failed" | "retrying" }
  | { is: "here"; parts: Parts };

interface Waiter<Parts> {
  task: (parts: Parts) => void;
  lost: (() => void) | undefined;
}

/**
 * A part of the editor that is a file of its own, as far as it is fetched: for everything that has
 * to work before it is here. A page that never needs the part never asks for it.
 *
 * What may be such a part has one rule: what answers a key, a paste or a drop is in the first
 * chunk. Whatever a person does to the page is done within that key press, where the selection is
 * then. A part that comes later only draws or sends what stands on the page by then, finds it by
 * its id, and never reads the selection, which is somebody's next place of work by the time it has
 * come. What can only be asked of such a part, like the entries of a menu, says that it is loading.
 */
export interface Lazy<Parts> {
  /** For what is drawn meanwhile. */
  state: Store<Fetched<Parts>>;
  /** What was fetched, once it has come. */
  here: () => Parts | null;
  /** Begins to fetch it, unless that was done before: a page that will need it wants it. */
  want: () => void;
  /** The same for something a person did: it tries once more after it could not be fetched. */
  demand: () => void;
  /**
   * Does something with what is fetched: at once when it is here, else when it has come, and then
   * before anything is drawn with it. This alone fetches nothing. `lost` is called instead when
   * it could not be fetched; a task without one waits until somebody tries again. Returns how to
   * give the task up.
   */
  whenHere: (task: (parts: Parts) => void, lost?: () => void) => () => void;
}

const nothing = (): void => undefined;

export function lazily<Parts>(load: () => Promise<Parts>): Lazy<Parts> {
  const state = createStore<Fetched<Parts>>({ is: "unasked" });
  let here: Parts | null = null;
  let waiting: Waiter<Parts>[] = [];
  const arrived = (parts: Parts) => {
    here = parts;
    try {
      // What waited is done before anything is drawn with the part.
      // One task may give up another that has not had its turn, so each is taken as it comes.
      for (let next = waiting.shift(); next; next = waiting.shift()) next.task(parts);
    } finally {
      state.set({ is: "here", parts });
    }
  };
  const failed = () => {
    const lost = waiting.filter((waiter) => waiter.lost !== undefined);
    waiting = waiting.filter((waiter) => waiter.lost === undefined);
    state.set({ is: "failed" });
    for (const waiter of lost) waiter.lost?.();
  };
  const begin = (is: "fetching" | "retrying") => {
    state.set({ is });
    load().then(arrived, failed);
  };
  return {
    state,
    here: () => here,
    want: () => {
      if (state.get().is === "unasked") begin("fetching");
    },
    demand: () => {
      const now = state.get().is;
      if (now === "unasked") begin("fetching");
      else if (now === "failed") begin("retrying");
    },
    whenHere: (task, lost) => {
      if (here) {
        task(here);
        return nothing;
      }
      const waiter: Waiter<Parts> = { task, lost };
      waiting.push(waiter);
      return () => {
        waiting = waiting.filter((one) => one !== waiter);
      };
    },
  };
}

/** Fetches the part, and tells when it is here. Fails when it cannot be fetched. */
export const fetched = <Parts>(lazy: Lazy<Parts>): Promise<void> =>
  new Promise<void>((resolve, reject) => {
    lazy.whenHere(
      () => resolve(),
      () => reject(new Error("A part of the editor could not be fetched")),
    );
    lazy.demand();
  });

/** Begins to fetch the part when the browser has nothing else to do, so that it is here when asked for. */
export function wantWhenIdle<Parts>(lazy: Lazy<Parts>): () => void {
  if (typeof requestIdleCallback !== "function") {
    const timer = setTimeout(lazy.want, 200);
    return () => clearTimeout(timer);
  }
  const asked = requestIdleCallback(lazy.want, { timeout: 2000 });
  return () => cancelIdleCallback(asked);
}
