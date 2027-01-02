import { createStore, type Store } from "@/lib/store";
import { madeWay, NO_PLAYERS, type Players } from "@/ui/shown/embed/players";

import type { Playing } from "./sources";

/** What the reader of each page has asked to see. Nothing of it is kept anywhere else, and it goes with the page. */
const pages = new WeakMap<Playing, Store<Players>>();

export function playersOf(page: Playing): Store<Players> {
  const known = pages.get(page);
  if (known !== undefined) return known;
  const players = createStore(NO_PLAYERS);
  pages.set(page, players);
  return players;
}

/**
 * The reader lets the keyboard into a frame of ours, which shows what somebody wrote. Whichever frame of another site the page
 * shows is a card again.
 */
export function makeWay(page: Playing): void {
  const players = playersOf(page);
  players.set(madeWay(players.get()));
}
