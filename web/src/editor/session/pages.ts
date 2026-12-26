import { onErase } from "@/lib/erasers";
import { holdSignIn } from "@/lib/session-end";

import { board } from "./board";
import { Pool } from "./pool";

/** The pages that are open in this tab. */
export const pool = new Pool();

// Before anybody is asked to sign in again, what is unsent is on screen for copying.
holdSignIn(() => pool.beforeSignIn());

/**
 * The person at this browser changes: every page is closed without a question, and nothing of the
 * last person stays on screen. An eraser runs once, so it is registered again for the next person.
 */
function erase(): void {
  pool.drop();
  board.erase();
  onErase(erase);
}

onErase(erase);
