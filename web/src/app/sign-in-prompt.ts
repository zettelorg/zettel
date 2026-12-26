import { useSyncExternalStore } from "react";

const listeners = new Set<() => void>();
let open = false;

function set(next: boolean): void {
  open = next;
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
 */
export const signInPrompt = {
  isOpen: () => open,
  open: () => set(true),
  close: () => set(false),
};

export function useSignInPrompt(): boolean {
  return useSyncExternalStore(subscribe, signInPrompt.isOpen);
}
