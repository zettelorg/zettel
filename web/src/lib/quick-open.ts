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

/** What was typed after the key, before a box was there to type into. */
export interface TypedEarly {
  text: string;
  /** Enter followed the text. */
  enter: boolean;
}

/** How long after the key what is typed is kept for the box. Its code is there well within. */
const EARLY_MS = 3000;

let state: Opening = { open: false, since: "" };
const listeners = new Set<() => void>();
const nothingTyped: TypedEarly = { text: "", enter: false };
let early = nothingTyped;
/** When the key asked for the switcher, on the clock of the events. Not a button: nobody types after that. */
let pressedAt = -Infinity;
/** A box has taken what was typed early, and every key since is its own. */
let boxThere = false;

function set(open: boolean): void {
  if (open === state.open) return;
  early = nothingTyped;
  boxThere = false;
  pressedAt = -Infinity;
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
  /**
   * For the box of the switcher, once it is drawn: what was typed since the key, to begin with.
   * From then on the keys are the box's own.
   */
  takeTyped: (): TypedEarly => {
    const typed = early;
    early = nothingTyped;
    boxThere = true;
    return typed;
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
  if (state.open) pressedAt = event.timeStamp;
}

/** What a key makes of the text typed so far, or `null` for a key that writes nothing. */
function typedWith({ text, enter }: TypedEarly, key: string): TypedEarly | null {
  // After Enter the text is complete.
  if (enter) return null;
  if (key === "Enter") return { text, enter: true };
  if (key === "Backspace") return { text: text.slice(0, -1), enter };
  return key.length === 1 ? { text: text + key, enter } : null;
}

/** Whether a key comes between the switcher's key and its box, and is no shortcut or composition. */
function comesEarly(event: KeyboardEvent): boolean {
  if (!state.open || boxThere || event.timeStamp - pressedAt > EARLY_MS) return false;
  return !(event.isComposing || event.ctrlKey || event.metaKey || event.altKey);
}

/**
 * A key that follows the one that asked for the switcher, while no box is there to take it: on
 * a first visit the switcher's code is still on its way. What it writes is kept for the box, and
 * kept from whatever has the focus, which it was not meant for. Only for a moment: a switcher
 * that does not come must not swallow what is typed. Escape takes the request back.
 */
function onEarlyKey(event: KeyboardEvent): void {
  if (!comesEarly(event)) return;
  const escaped = event.key === "Escape";
  const typed = escaped ? nothingTyped : typedWith(early, event.key);
  if (typed === null) return;
  if (escaped) set(false);
  else early = typed;
  event.preventDefault();
  event.stopPropagation();
}

/**
 * Takes the key from anywhere in the window until the result is called, as long as `mayTake`
 * says so: where nobody is signed in, the key stays the browser's. It is heard last, after
 * everything the key was pressed in, and only if none of that has prevented it; and once, however
 * many listen. A field that keeps its keys from what is around it has to let this one pass.
 */
export function listenForSwitcherKey(mayTake: () => boolean): () => void {
  takers.add(mayTake);
  if (takers.size === 1) {
    window.addEventListener("keydown", onKey);
    // Before anything else hears them: these keys are the switcher's already.
    window.addEventListener("keydown", onEarlyKey, { capture: true });
  }
  return () => {
    takers.delete(mayTake);
    if (takers.size > 0) return;
    window.removeEventListener("keydown", onKey);
    window.removeEventListener("keydown", onEarlyKey, { capture: true });
  };
}
