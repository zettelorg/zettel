import { behaviourOf, NoAnswer } from "@/api/errors";
import { holdSignIns, request } from "@/api/request";
import { clearSignOutOwed, signOutOwed, tellingOfSignOut } from "@/lib/signed-out";

/** How long the server gets to end a session. The person is signed out here without it. */
const SIGN_OUT_PATIENCE = 5000;

const LOGOUT = "POST /api/auth/logout";

/**
 * Tells the server to end the session, and fails when it may still hold it. An answer that
 * nobody is signed in is as good as the one that it was ended.
 *
 * The answer takes the browser's cookie away, whoever it belongs to by then. So a try never
 * outlives what waits for it: it is given up after `SIGN_OUT_PATIENCE`, and when its page goes,
 * and the request is not kept alive (`request.ts`).
 */
async function endSession(): Promise<void> {
  const stop = new AbortController();
  let giveUp: () => void = () => undefined;
  const givenUp = new Promise<never>((_resolve, reject) => {
    giveUp = () => {
      stop.abort();
      reject(new NoAnswer(LOGOUT));
    };
  });
  const timer = setTimeout(giveUp, SIGN_OUT_PATIENCE);
  window.addEventListener("pagehide", giveUp);
  const told = request(LOGOUT, {}, stop.signal).catch((error: unknown) => {
    if (behaviourOf(error) !== "sign_in") throw error;
  });
  try {
    await Promise.race([told, givenUp]);
  } finally {
    clearTimeout(timer);
    window.removeEventListener("pagehide", giveUp);
  }
}

/** What only one page of this browser has at a time: a sign-out on its way, or a sign-in. */
const TURN = "zettel:sign-out";

/** The turns of this page alone, for a browser without locks: all that such a page can know. */
let last: Promise<unknown> = Promise.resolve();

/**
 * Does `work` when nothing else that was given to this is under way, in any tab of this browser,
 * and keeps the rest waiting until it is over. A page that goes gives its turn up.
 */
function inTurn<Result>(work: () => Promise<Result>): Promise<Result> {
  if ("locks" in navigator) return navigator.locks.request(TURN, work);
  const next = last.then(work, work);
  last = next.catch(() => undefined);
  return next;
}

/** In its turn: tells the server of a sign-out that it has not heard of, if there still is one. */
async function tell(): Promise<void> {
  // Another tab may have told it meanwhile.
  if (!signOutOwed()) return;
  tellingOfSignOut(true);
  try {
    await endSession();
    clearSignOutOwed();
  } finally {
    tellingOfSignOut(false);
  }
}

/**
 * Tells the server of a sign-out it has not heard of, if there is one. It fails when the server
 * may still hold the session: the note stays, and whoever asks next tries again.
 *
 * One try is under way at a time in the whole browser, and the next begins when the one before
 * was answered or given up: an answer that is still awaited could take away the cookie of
 * whoever signs in meanwhile.
 */
export function settleSignOut(): Promise<void> {
  return inTurn(tell);
}

/** The try of a page that does not wait for it: one at a time, waiting or under way. */
let background: Promise<void> | null = null;

/**
 * Starts the telling for a caller that does not wait: the page that signs out, and the login page
 * after it. A failure leaves the note for the next.
 */
export function startSettlingSignOut(): void {
  background ??= settleSignOut()
    .catch(() => undefined)
    .finally(() => {
      background = null;
    });
}

/**
 * A request that signs somebody in has the same turn as a sign-out: it is sent when no sign-out
 * is under way in any tab, after the server has ended the session of the last person, and not at
 * all when that fails. No sign-out begins while it is on its way.
 */
holdSignIns((send) =>
  inTurn(async () => {
    await tell();
    return send();
  }),
);
