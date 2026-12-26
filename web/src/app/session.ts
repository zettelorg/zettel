import { queryOptions, useSuspenseQuery } from "@tanstack/react-query";
import { notFound, useParams } from "@tanstack/react-router";

import { keys } from "@/api/keys";
import type { Me, SessionState, WorkspaceSummary } from "@/api/pending";
import { request } from "@/api/request";
import { leaveFor, reload, type Destination } from "@/lib/leave";

import {
  browserOwner,
  claimBrowser,
  eraseLocalData,
  eraseMemory,
  eraseSavedData,
  rememberSignOut,
} from "./erase";
import { queryClient } from "./query-client";
import { signInPrompt } from "./sign-in-prompt";
import { announcePerson, onPersonChange } from "./tabs";

export { eraseLocalData };

/** The person this page is drawn for, or `null` when it is for nobody in particular. */
function currentPerson(): Me | null {
  const session = queryClient.getQueryData<SessionState>(keys.session);
  return session?.state === "authenticated" ? session.me : null;
}

/**
 * Where every tab goes after a sign-out. `signed_out` keeps the login page from sending the person
 * straight to a single sign-on provider, which would sign them in again.
 */
const signedOut = "/login?signed_out";

/** A database can hang. The next page then finds whose the disk is, and erases it before use. */
const longestErase = 3000;

/** Drops everything of this page's person and starts the app again as a new document. */
async function startAgain(at: Destination): Promise<void> {
  const mine = currentPerson();
  // Someone who signed in in another tab may have saved something already.
  const keepDisk = mine !== null && browserOwner(mine) === "other";
  const timeout = new Promise((resolve) => setTimeout(resolve, longestErase));
  try {
    await Promise.race([keepDisk ? eraseMemory() : eraseLocalData(), timeout]);
  } finally {
    if (at === signedOut) rememberSignOut();
    leaveFor(at);
  }
}

/** Someone else signed in. The page is about to go, so nobody waits for an answer. */
function giveWay(): Promise<never> {
  void startAgain("/");
  return new Promise(() => undefined);
}

async function loadSession(signal: AbortSignal): Promise<SessionState> {
  const now = await request("GET /api/session", {}, signal);
  const before = currentPerson();
  if (now.state !== "authenticated") {
    if (before === null) return now;
    // The session ended under an open page. The page stays, with what was typed into it, and the
    // dialog above it asks to sign in again.
    signInPrompt.open();
    return { state: "authenticated", me: before };
  }
  if (before !== null && before.user_id !== now.me.user_id) return giveWay();
  // A single sign-on provider leads back to a new page, so this is where such a sign-in shows.
  if (await claimBrowser(now.me)) announcePerson(now.me.user_id);
  return now;
}

/**
 * Who is using this browser. The router loads it before the first screen, and again before the
 * next one once it was invalidated. Invalidate `keys.session` after a change to the person or
 * their workspaces.
 */
export const sessionQuery = queryOptions({
  queryKey: keys.session,
  queryFn: ({ signal }) => loadSession(signal),
  staleTime: Infinity,
  gcTime: Infinity,
  // Without a session there is no screen, only the error screen, which says it already.
  meta: { handles: "all" },
});

export function useSession(): SessionState {
  return useSuspenseQuery(sessionQuery).data;
}

/** The person who is signed in. For screens that only they can reach. */
export function useMe(): Me {
  const session = useSession();
  if (session.state !== "authenticated") throw new Error("useMe() needs someone signed in");
  return session.me;
}

/**
 * The workspace in the address, for screens below `/w/$slug`. One the person is not a member of
 * shows "not found", the same as one that does not exist.
 */
export function useWorkspace(): WorkspaceSummary {
  const { slug } = useParams({ strict: false });
  const workspace = useMe().workspaces.find((one) => one.slug === slug);
  if (workspace === undefined) throw notFound();
  return workspace;
}

/** The same person is back. What failed meanwhile is loaded again, and the page stays. */
function welcomeBack(): void {
  signInPrompt.close();
  void queryClient.invalidateQueries();
}

/**
 * Call it with the person a sign-in, a setup or an accepted invite answered with, on the login page
 * and in the dialog alike. It tells the other tabs. For the person who was signed in before, the
 * page stays as it is; for someone else everything is erased and the app starts again at `/`.
 * The login page then calls `router.invalidate()`, which leads on to `next`.
 */
export async function completeSignIn(me: Me): Promise<void> {
  const before = currentPerson();
  if (before !== null && before.user_id !== me.user_id) {
    announcePerson(me.user_id);
    return startAgain("/");
  }
  await claimBrowser(me);
  announcePerson(me.user_id);
  const session: SessionState = { state: "authenticated", me };
  queryClient.setQueryData(sessionQuery.queryKey, session);
  if (before !== null) welcomeBack();
}

/**
 * Ends the session, erases this browser's copy of the data and loads the login page, in every tab.
 * When the server cannot be told, the person is still signed in: this throws and the page stays,
 * but nothing remains on disk. Call it through `useMutation`, which then shows the error.
 */
export async function signOut(): Promise<void> {
  try {
    await request("POST /api/auth/logout", {});
  } catch (error) {
    await eraseSavedData();
    throw error;
  }
  announcePerson(null);
  await startAgain(signedOut);
}

function followOtherTab(person: string | null): void {
  const mine = currentPerson();
  if (mine === null) {
    // Nothing here to protect. The page stays, and asks who is signed in when it moves on.
    void queryClient.invalidateQueries({ queryKey: keys.session, refetchType: "none" });
  } else if (person === mine.user_id) {
    welcomeBack();
  } else {
    void startAgain(person === null ? signedOut : "/");
  }
}

/** Back can bring a page out of the browser's memory as it was, after its person has left. */
function checkRestored({ persisted }: PageTransitionEvent): void {
  const mine = currentPerson();
  if (!persisted || mine === null || browserOwner(mine) === "me") return;
  document.documentElement.hidden = true;
  reload();
}

/** Keeps this page in step with who the browser is signed in as, until the result is called. */
export function watchPerson(): () => void {
  const stop = onPersonChange(followOtherTab);
  window.addEventListener("pageshow", checkRestored);
  return () => {
    stop();
    window.removeEventListener("pageshow", checkRestored);
  };
}
