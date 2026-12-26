import { useEffect, useSyncExternalStore } from "react";

/**
 * Whether the switcher is open, for whatever opens it: its key, the row in the sidebar, a button
 * anywhere else. `since` is when it was opened, for the times its rows show.
 */
interface Opening {
  open: boolean;
  since: string;
}

let state: Opening = { open: false, since: "" };
const listeners = new Set<() => void>();

function set(open: boolean): void {
  if (open === state.open) return;
  state = { open, since: open ? new Date().toISOString() : state.since };
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export const openSwitcher = () => {
  set(true);
};
export const closeSwitcher = () => {
  set(false);
};

export function useSwitcherOpening(): Opening {
  return useSyncExternalStore(subscribe, () => state);
}

/** Ctrl or Cmd + K, nothing else held, and nobody else's. Pressed again, it closes. */
function onKey(event: KeyboardEvent): void {
  if (event.key.toLowerCase() !== "k" || !(event.metaKey || event.ctrlKey)) return;
  if (event.altKey || event.shiftKey || event.isComposing) return;
  // Something has taken the key for itself, as the text of a page does for a link over marked words.
  if (event.defaultPrevented) return;
  event.preventDefault();
  set(!state.open);
}

let users = 0;

/**
 * Opens the switcher on Ctrl or Cmd + K, from anywhere in the window, for as long as the caller is
 * mounted. However many call it, the key is heard once.
 */
export function useSwitcherHotkey(): void {
  useEffect(() => {
    users += 1;
    if (users === 1) window.addEventListener("keydown", onKey);
    return () => {
      users -= 1;
      if (users === 0) window.removeEventListener("keydown", onKey);
    };
  }, []);
}
