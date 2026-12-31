import { countSignIn, signInCount } from "@/lib/session-end";

/**
 * The part of `events.ts` that the session needs. It is apart from the rest because the first load has
 * the session, and needs no socket yet.
 */

/** How to open the sockets again that ended with their session. */
const waitingForSignIn = new Set<() => void>();

/** The same person has a session again, so every socket that ended for want of one goes on. */
export function resumeWorkspaceEvents(): void {
  countSignIn();
  const waiting = [...waitingForSignIn];
  waitingForSignIn.clear();
  for (const connect of waiting) connect();
}

/**
 * Connects once the person has signed in again, and `true` until then. If they have since the
 * socket was opened, it ended with the session before that, and the new one is tried at once.
 */
export function waitForSignIn(connect: () => void, signInsBefore: number): boolean {
  if (signInCount() === signInsBefore) {
    waitingForSignIn.add(connect);
    return true;
  }
  connect();
  return false;
}

/** Whoever waited has gone. */
export function waitNoMore(connect: () => void): void {
  waitingForSignIn.delete(connect);
}
