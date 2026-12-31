import { onErase } from "@/lib/erasers";
import { holdSignIn } from "@/lib/session-end";

import { board } from "./board";
import { KeptText, readPage } from "./kept-text";
import { Pool } from "./pool";

/** The pages that are open in this tab. */
export const pool = new Pool();

const keepText = () =>
  new KeptText({
    words: () => pool.words(),
    read: (page) => readPage(pool.get(page)?.view ?? null),
  });

/** What of the pages is not stored, written down in case the tab goes. */
let kept = keepText();

// Before anybody is asked to sign in again, what is unsent is on screen for copying.
holdSignIn(() => pool.beforeSignIn());

/**
 * The person at this browser changes: every page is closed without a question, and nothing of the
 * last person stays on screen. An eraser runs once, so it is registered again for the next person.
 */
function erase(): void {
  kept.end();
  pool.drop();
  board.erase();
  kept = keepText();
  onErase(erase);
}

onErase(erase);
