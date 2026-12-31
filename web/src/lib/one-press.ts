import { useEffect, useRef } from "react";

/** How long after it was sent a request takes a press for the second one of a double press. */
export const SECOND_PRESS_MS = 1000;

/**
 * For a button that sends something which must be sent once. `pending` is true only once its
 * owner is drawn again, which a slow device does after the second press of a double click: that
 * one would send it again. So the result knows at once that it was sent, and runs `act` for the
 * first press only. It forgets when the request has ended, and after a moment in any case: a
 * press that started no request leaves nothing stuck.
 *
 * An answer can be there before the owner was ever drawn with `pending`. `ended`, how many
 * requests have ended so far, says so then: without it, the next press on purpose would be lost if
 * it came within that moment.
 */
export function useOnePress(pending: boolean, ended = 0): (act: () => void) => void {
  const sentAt = useRef<number | null>(null);
  useEffect(() => {
    if (!pending) sentAt.current = null;
  }, [pending, ended]);
  return (act) => {
    const now = Date.now();
    const justSent = sentAt.current !== null && now - sentAt.current < SECOND_PRESS_MS;
    if (pending || justSent) return;
    sentAt.current = now;
    act();
  };
}

/**
 * Presses closer together than this are one. A held key repeats faster than anybody presses
 * twice on purpose, also where it arrives as presses of its own, without the mark of a repeat,
 * as from a remote desktop or the keyboard of a phone.
 */
export const HELD_KEY_MS = 300;

export interface NewPress {
  /** Told of every key that goes down in the row: a key that repeats is no new press. */
  key: (event: { repeat: boolean }) => void;
  /** Runs what a press asks for, when that press is one of its own. */
  act: (run: () => void) => void;
}

/**
 * For what a press does to the next thing in a row, such as taking a tag off, after which its
 * neighbour has the focus or the mark: a key that is held must not go on down the row. What was
 * asked for is done only for a press that begins after the last one is over, and a moment later
 * than that. Every press in between puts that moment off, so that a key that stays down does
 * nothing however long it does.
 */
export function useNewPress(): NewPress {
  const last = useRef<number | null>(null);
  return {
    key: (event) => {
      if (event.repeat) last.current = Date.now();
    },
    act: (run) => {
      const now = Date.now();
      const soon = last.current !== null && now - last.current < HELD_KEY_MS;
      last.current = now;
      if (!soon) run();
    },
  };
}
