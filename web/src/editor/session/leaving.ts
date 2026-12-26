import { board, type Elsewhere, isNoWork, KeptOpen, NOWHERE, type WayOut } from "./board";
import type { Session } from "./session";
import { mayStillSave, unsentOf, workOf } from "./work";

/** How often the question looks whether everything is saved by now. */
export const LOOK_AGAIN_MS = 1000;
/** How long changes on their way get to arrive before the question is asked. */
export const SETTLE_MS = 300;

const nowhere = (): Promise<Elsewhere> => Promise.resolve(NOWHERE);

const isClear = (there: Elsewhere): boolean => isNoWork(there) && there.silent === 0;

/** Resolves when nothing of these page views is unsent any more, or after a moment. */
function settle(sessions: readonly Session[]): Promise<void> {
  return new Promise((resolve) => {
    const stops: (() => void)[] = [];
    const done = () => {
      clearTimeout(timer);
      for (const stop of stops) stop();
      resolve();
    };
    const timer = setTimeout(done, SETTLE_MS);
    const look = () => {
      if (!sessions.some((session) => session.hasUnsent)) done();
    };
    for (const session of sessions) stops.push(session.subscribe(look));
    look();
  });
}

/**
 * Shows what is not saved, here and in the other tabs, and looks again every second. Resolves with
 * `true` when everything is saved or the person says to go all the same, `false` when they stay.
 */
function ask(
  way: WayOut,
  sessions: () => readonly Session[],
  first: Elsewhere,
  elsewhere: () => Promise<Elsewhere>,
): Promise<boolean> {
  return new Promise((resolve) => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let isOver = false;
    const decide = (leave: boolean) => {
      if (isOver) return;
      isOver = true;
      clearTimeout(timer);
      board.setLeaving(null);
      resolve(leave);
    };
    const show = (there: Elsewhere) => {
      const here = sessions();
      const { uploads } = workOf(here);
      // A tab that does not answer may wake up and save: that is worth a wait as well.
      const waits = mayStillSave(here) || !isClear(there);
      // Somebody who signs in is told that there is something, never what: it is not theirs to read.
      const unsent = way === "sign_in" ? [] : unsentOf(here);
      board.setLeaving({ way, unsent, uploads, elsewhere: there, waits, decide });
      timer = setTimeout(() => void look(), LOOK_AGAIN_MS);
    };
    const look = async () => {
      const there = await elsewhere();
      if (isOver) return;
      if (isNoWork(workOf(sessions())) && isClear(there)) decide(true);
      else show(there);
    };
    show(first);
  });
}

/**
 * Lets the person go the way they asked for once nothing is unsaved: neither in these page views
 * nor where `elsewhere` looks, which is the other tabs of the browser. Changes on their way get a
 * moment. What is not saved then is shown, with the wait for it, and the person decides: this
 * rejects with `KeptOpen` when they stay.
 */
export async function leaveWhenSaved(
  way: WayOut,
  sessions: () => readonly Session[],
  elsewhere: () => Promise<Elsewhere> = nowhere,
): Promise<void> {
  if (sessions().some((session) => session.hasUnsent)) await settle(sessions());
  const there = await elsewhere();
  const isSaved = isNoWork(workOf(sessions())) && isClear(there);
  if (!isSaved && !(await ask(way, sessions, there, elsewhere))) throw new KeptOpen();
}
