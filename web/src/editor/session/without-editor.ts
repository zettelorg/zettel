import { onErase } from "@/lib/erasers";

import { board, type Elsewhere, isNoWork, KeptOpen, type UnsavedWork, type WayOut } from "./board";

/**
 * What is unsaved while the code of the editor is not there, which has the pages and the dialog that asks: it has not come yet, or it
 * never does. What others hold (`board.hold`) is unsaved then as well, and nobody may lose it unasked, or be kept from leaving.
 */

/** How much that is. No page is open without the editor. */
export const workHeld = (): UnsavedWork => ({
  pages: new Set(board.held().map(({ page }) => page)).size,
  uploads: 0,
});

/** How long what is on its way to the server gets to arrive before the question. */
export const ARRIVES_WITHIN_MS = 1000;
/** How long the code of the editor gets to come, for its own question: on a dead connection that can take minutes. */
export const COMES_WITHIN_MS = 4000;

/** The code, or `null` if it does not come in time. */
export function inTime<Code>(coming: Promise<Code>): Promise<Code | null> {
  return new Promise((resolve) => {
    const giveUp = () => resolve(null);
    const timer = setTimeout(giveUp, COMES_WITHIN_MS);
    void coming.then(resolve, giveUp).finally(() => clearTimeout(timer));
  });
}

/** Resolves when nothing is held any more, or after a moment. */
function arrived(): Promise<void> {
  return new Promise((resolve) => {
    const done = () => {
      clearTimeout(timer);
      stop();
      resolve();
    };
    const look = () => {
      if (isNoWork(workHeld())) done();
    };
    const timer = setTimeout(done, ARRIVES_WITHIN_MS);
    const stop = board.subscribe(look);
    look();
  });
}

/** What the question says: what is lost, and what the button of the browser does. */
const questions: Record<WayOut, string> = {
  sign_out:
    "Not everything is saved yet. If you sign out now, what is not saved is gone from this browser.\n\nSign out all the same?",
  delete_account:
    "Not everything is saved yet. If you delete your account now, what is not saved is gone.\n\nDelete it all the same?",
  sign_in:
    "Changes of somebody else are not saved. They were made in this browser before you signed in. If you go on, they are gone from it.\n\nSign in, and drop them?",
};

/**
 * Asks with the dialog of the browser, which needs no code, unless everything is saved by then. It rejects with `KeptOpen` when the
 * person stays.
 */
export async function askPlainly(way: WayOut, elsewhere: () => Promise<Elsewhere>): Promise<void> {
  await arrived();
  const there = await elsewhere();
  if (isNoWork(workHeld()) && isNoWork(there) && there.silent === 0) return;
  if (!window.confirm(questions[way])) throw new KeptOpen();
}

let isWatching = false;

/** Whoever signs out has been asked: what was held goes with the rest, or the browser would ask once more. */
export function eraseWithTheRest(): void {
  if (isWatching) return;
  isWatching = true;
  onErase(() => {
    isWatching = false;
    board.erase();
  });
}
