import type * as Y from "yjs";

import { createStore, type Store } from "../store";
import type * as Parts from "./fileParts";
import type { Uploads } from "./uploads";

/**
 * What draws pictures and files and puts them on a page. It is a file of its own, which a page
 * without pictures and files never asks for.
 */
export type FileParts = typeof Parts;

export type LoadFiles = () => Promise<FileParts>;

/** How far the fetching is. `retrying`: it failed, and somebody asked once more. */
export type Fetched =
  | { is: "unasked" | "fetching" | "failed" | "retrying" }
  | { is: "here"; parts: FileParts };

interface Waiter {
  task: (parts: FileParts) => void;
  lost: (() => void) | undefined;
}

/** Pictures and files as far as they are fetched, for everything that has to work before they are. */
export interface LazyFiles {
  /** For what is drawn meanwhile. */
  state: Store<Fetched>;
  /** What was fetched, once it has come. */
  here: () => FileParts | null;
  /** Begins to fetch it, unless that was done before: a page that has a picture wants it. */
  want: () => void;
  /** The same for something a person did: it tries once more after it could not be fetched. */
  demand: () => void;
  /**
   * Does something with what is fetched: at once when it is here, else when it has come, and then
   * before anything is drawn with it. This alone fetches nothing. `lost` is called instead when
   * it could not be fetched; a task without one waits until somebody tries again. Returns how to
   * give the task up.
   */
  whenHere: (task: (parts: FileParts) => void, lost?: () => void) => () => void;
}

const nothing = (): void => undefined;

export function lazyFiles(load: LoadFiles): LazyFiles {
  const state = createStore<Fetched>({ is: "unasked" });
  let here: FileParts | null = null;
  let waiting: Waiter[] = [];
  const arrived = (parts: FileParts) => {
    here = parts;
    try {
      // A file that is copied here, an upload that begins: its block is first drawn knowing of it.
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
      const waiter: Waiter = { task, lost };
      waiting.push(waiter);
      return () => {
        waiting = waiting.filter((one) => one !== waiter);
      };
    },
  };
}

/**
 * What every page fetches unless it is told another way. A browser fetches the file once. After a
 * failure it is asked again, which a browser older than those of late 2026 answers from memory:
 * there, trying again fails until the page is loaded anew.
 */
export const sharedFiles = lazyFiles(() => import("./fileParts"));

/** Fetches them, and tells when they are here. Fails when they cannot be fetched. */
export const fetched = (lazy: LazyFiles = sharedFiles): Promise<void> =>
  new Promise<void>((resolve, reject) => {
    lazy.whenHere(
      () => resolve(),
      () => reject(new Error("Pictures and files could not be fetched")),
    );
    lazy.demand();
  });

/**
 * The uploads of a document, for whoever may ask before pictures and files are fetched. Until then
 * nothing is on its way. A subscriber is told when that has changed by the time they have come, and
 * about every change after it.
 */
export function uploadsWith(lazy: LazyFiles, doc: Y.Doc): Uploads {
  let real: Uploads | null = null;
  const now = (): Uploads | null => {
    real ??= lazy.here()?.uploadsOf(doc) ?? null;
    return real;
  };
  return {
    pending: () => now()?.pending() ?? 0,
    subscribe: (listener) => {
      const isLate = lazy.here() === null;
      let stop = nothing;
      const forget = lazy.whenHere((parts) => {
        real ??= parts.uploadsOf(doc);
        stop = real.subscribe(listener);
        // What waited for the same moment, a dropped file, may be on its way already.
        if (isLate && real.pending() > 0) listener();
      });
      return () => {
        forget();
        stop();
      };
    },
  };
}

/**
 * The files that are on their way to a document. While there are any, whoever holds the document
 * keeps it open and connected, and asks before the tab is closed: the answer is written into the
 * document, and a document that is gone by then loses the file.
 */
export const uploadsOf = (doc: Y.Doc): Uploads => uploadsWith(sharedFiles, doc);

/**
 * A document was given up for another one of the same page. What is on its way to the old one
 * arrives in the new one. Before pictures and files are fetched nothing is on its way.
 */
export function passWith(lazy: LazyFiles, from: Y.Doc, to: Y.Doc): void {
  lazy.here()?.passOn(from, to);
}

export const passOn = (from: Y.Doc, to: Y.Doc): void => passWith(sharedFiles, from, to);
