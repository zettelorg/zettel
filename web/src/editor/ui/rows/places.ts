import type { BlockId, PageId, ViewId } from "@/api/types";

import { createStore, type Store } from "../store";

/**
 * A place in the text where the rows of a database are shown. The editor makes it and keeps nothing of a database but which one
 * it is: whoever has the pages draws the rows there.
 */
export interface DatabasePlace {
  /** Another one for each place of each editor. */
  key: number;
  /** The block that it is the inside of. */
  block: BlockId | null;
  element: HTMLElement;
  page: PageId | null;
  view: ViewId | null;
  /** Shows another view there, for everybody who reads the page. */
  showView: (view: ViewId) => void;
  /** What stands there is as high as it is going to be: until then its height is the one that it had the last time. */
  drawn: () => void;
  /** Gives the keyboard back to the text, with the block chosen. */
  leave: () => void;
}

/** The databases in one text, and whether somebody is about to choose one for it. */
export interface DatabasePlaces {
  list: Store<readonly DatabasePlace[]>;
  /** Puts the database there that the person has chosen, or gives the keyboard back (`null`). `null`: nobody chooses. */
  choosing: Store<((chosen: PageId | null) => void) | null>;
}

export const createDatabasePlaces = (): DatabasePlaces => ({
  list: createStore<readonly DatabasePlace[]>([]),
  choosing: createStore<((chosen: PageId | null) => void) | null>(null),
});
