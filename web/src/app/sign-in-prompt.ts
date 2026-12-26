import { useSyncExternalStore } from "react";

import type { SignInProof } from "@/features/auth";
import { signInHeld } from "@/lib/session-end";

const listeners = new Set<() => void>();
/** The proof the open dialog asks for, or `null` while it is closed. */
let wanted: SignInProof | null = null;

function set(next: SignInProof | null): void {
  wanted = next;
  for (const notify of listeners) notify();
}

function subscribe(notify: () => void): () => void {
  listeners.add(notify);
  return () => {
    listeners.delete(notify);
  };
}

/** Asked for after a session ended, and held back until what is unsent has been seen. */
let waiting = false;

/** Opens once everything that has to be shown first was seen, unless it was closed meanwhile. */
function openWhenSeen(seen: Promise<void>): void {
  waiting = true;
  void seen.then(() => {
    if (!waiting) return;
    waiting = false;
    set(wanted ?? "any");
  });
}

/**
 * Whether the sign-in dialog is open above the current page. It lives outside React because a
 * failed request opens it, wherever that was made.
 *
 * `open()` is for a session that has ended. Whatever holds something of the person that is not
 * saved shows it first (`holdSignIn`), and the dialog opens when that was seen: after the question,
 * the next one to sign in may be somebody else. It counts as open while it waits.
 *
 * `open("fresh")` is for an action that wants the person to prove now who they are, although they
 * are signed in. It stands until the dialog closes: a session that ends meanwhile is settled by
 * the same sign-in.
 */
export const signInPrompt = {
  isOpen: () => wanted !== null || waiting,
  /** The session is over, whether or not the dialog is still open. */
  hasEnded: () => ended,
  open: (proof: SignInProof = "any") => {
    // Asked for any proof, the server knows no session: it has ended.
    if (proof === "any") ended = true;
    if (proof === "fresh" || wanted !== null) {
      waiting = false;
      set(wanted === "fresh" ? "fresh" : proof);
      return;
    }
    if (waiting) return;
    const seen = signInHeld();
    if (seen === null) {
      set(proof);
      return;
    }
    openWhenSeen(seen);
    // Whoever watches the session learns at once that it is over.
    set(null);
  },
  /** The dialog was put away. A session that has ended is still ended. */
  close: () => {
    waiting = false;
    set(null);
  },
  /** The person has a session again. */
  signedIn: () => {
    ended = false;
    waiting = false;
    set(null);
  },
};

/**
 * The server has said that the session is over, and nobody has signed in since. The dialog may
 * have been put away: what the page still shows is then to read and copy, and nothing more.
 */
let ended = false;

/** Whether the session has ended under this page. */
export function useSessionEnded(): boolean {
  return useSyncExternalStore(subscribe, () => ended);
}

/** The proof to ask for, or `null` while nothing asks. */
export function useSignInPrompt(): SignInProof | null {
  return useSyncExternalStore(subscribe, () => wanted);
}
