import type * as Y from "yjs";

import { type Lazy, lazily } from "../lazy";
import type * as Parts from "./fileParts";
import type { Uploads } from "./uploads";

/**
 * What draws pictures and files and puts them on a page. It is a file of its own, which a page
 * without pictures and files never asks for.
 */
export type FileParts = typeof Parts;

export type LoadFiles = () => Promise<FileParts>;

/** Pictures and files as far as they are fetched, for everything that has to work before they are. */
export type LazyFiles = Lazy<FileParts>;

export const lazyFiles = (load: LoadFiles): LazyFiles => lazily(load);

const nothing = (): void => undefined;

/**
 * What every page fetches unless it is told another way. A browser fetches the file once. After a
 * failure it is asked again, which a browser older than those of late 2026 answers from memory:
 * there, trying again fails until the page is loaded anew.
 */
export const sharedFiles = lazyFiles(() => import("./fileParts"));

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
