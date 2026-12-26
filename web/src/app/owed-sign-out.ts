import { behaviourOf, NoAnswer } from "@/api/errors";
import { holdSignIns, request } from "@/api/request";
import { clearSignOutOwed, signOutOwed, tellingOfSignOut } from "@/lib/signed-out";

/** How long the server gets to end a session. The person is signed out here without it. */
const SIGN_OUT_PATIENCE = 5000;

const LOGOUT = "POST /api/auth/logout";

/**
 * Tells the server to end the session, and fails when it may still hold it. An answer that
 * nobody is signed in is as good as the one that it was ended.
 */
async function endSession(): Promise<void> {
  const stop = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  const tooLate = new Promise<never>((_resolve, reject) => {
    timer = setTimeout(() => {
      stop.abort();
      reject(new NoAnswer(LOGOUT));
    }, SIGN_OUT_PATIENCE);
  });
  const told = request(LOGOUT, {}, stop.signal).catch((error: unknown) => {
    if (behaviourOf(error) !== "sign_in") throw error;
  });
  try {
    await Promise.race([told, tooLate]);
  } finally {
    clearTimeout(timer);
  }
}

/** The try that is on its way, so that two who ask share one request. */
let telling: Promise<void> | null = null;

/**
 * Tells the server of a sign-out it has not heard of, if there is one. It fails when the server
 * may still hold the session: the note stays, and whoever asks next tries again.
 *
 * Nobody waits for it but a sign-in. The page that signs out and the login page after it start it
 * and go on; a request that signs somebody in is held until it is through, and is not sent when
 * it fails, so that no session of the last person is left behind a new one.
 */
export function settleSignOut(): Promise<void> {
  if (!signOutOwed()) return Promise.resolve();
  if (telling !== null) return telling;
  tellingOfSignOut(true);
  const told = endSession()
    .then(clearSignOutOwed)
    .finally(() => {
      telling = null;
      tellingOfSignOut(false);
    });
  telling = told;
  return told;
}

/** Starts the telling for a caller that does not wait: a failure leaves the note for the next. */
export function startSettlingSignOut(): void {
  void settleSignOut().catch(() => undefined);
}

holdSignIns(settleSignOut);
