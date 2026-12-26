import { useSyncExternalStore } from "react";

import type { SignInProof } from "@/features/auth";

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

/**
 * Whether the sign-in dialog is open above the current page. It lives outside React because a
 * failed request opens it, wherever that was made.
 *
 * `open("fresh")` is for an action that wants the person to prove now who they are, although they
 * are signed in. It stands until the dialog closes: a session that ends meanwhile is settled by
 * the same sign-in.
 */
export const signInPrompt = {
  isOpen: () => wanted !== null,
  /** The session is over, whether or not the dialog is still open. */
  hasEnded: () => ended,
  open: (proof: SignInProof = "any") => {
    // Asked for any proof, the server knows no session: it has ended.
    if (proof === "any") ended = true;
    set(wanted === "fresh" ? "fresh" : proof);
  },
  /** The dialog was put away. A session that has ended is still ended. */
  close: () => set(null),
  /** The person has a session again. */
  signedIn: () => {
    ended = false;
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
