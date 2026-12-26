/**
 * Whether the quick switcher is asked for, and the key that asks. It is part of the first code a
 * page loads, although the switcher is not: a press that comes before the switcher's code is
 * there, or on a screen that has none, is remembered here until something can show it.
 */
export interface Opening {
  open: boolean;
  /** When it was asked for, for the times its rows show. */
  since: string;
}

let state: Opening = { open: false, since: "" };
const listeners = new Set<() => void>();

function set(open: boolean): void {
  if (open === state.open) return;
  state = { open, since: open ? new Date().toISOString() : state.since };
  for (const listener of listeners) listener();
}

export const quickOpen = {
  get: (): Opening => state,
  subscribe: (listener: () => void): (() => void) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },
  open: () => {
    set(true);
  },
  close: () => {
    set(false);
  },
};

/** Ctrl or Cmd + K, and nothing else held. */
export function isSwitcherKey(event: KeyboardEvent): boolean {
  if (event.key.toLowerCase() !== "k" || !(event.metaKey || event.ctrlKey)) return false;
  return !(event.altKey || event.shiftKey || event.isComposing);
}

/** Who listens, each with whether the key is theirs to take right now. */
const takers = new Set<() => boolean>();

function onKey(event: KeyboardEvent): void {
  // Whatever the key was pressed in has had it first. An editor that took it, to make a link of
  // marked text, has said so, and it is the editor's.
  if (event.defaultPrevented) return;
  if (!isSwitcherKey(event) || ![...takers].some((mayTake) => mayTake())) return;
  // The browser has a use of its own for the key.
  event.preventDefault();
  set(!state.open);
}

/**
 * Takes the key from anywhere in the window until the result is called, as long as `mayTake`
 * says so: where nobody is signed in, the key stays the browser's. It is heard last, after
 * everything the key was pressed in, and only if none of that has prevented it; and once, however
 * many listen. A field that keeps its keys from what is around it has to let this one pass.
 */
export function listenForSwitcherKey(mayTake: () => boolean): () => void {
  takers.add(mayTake);
  if (takers.size === 1) window.addEventListener("keydown", onKey);
  return () => {
    takers.delete(mayTake);
    if (takers.size === 0) window.removeEventListener("keydown", onKey);
  };
}
