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
  open: (proof: SignInProof = "any") => set(wanted === "fresh" ? "fresh" : proof),
  close: () => set(null),
};

/** The proof to ask for, or `null` while nothing asks. */
export function useSignInPrompt(): SignInProof | null {
  return useSyncExternalStore(subscribe, () => wanted);
}
