import { CancelledError, queryOptions, useSuspenseQuery } from "@tanstack/react-query";
import { notFound, useParams } from "@tanstack/react-router";
import { createContext, use } from "react";

import { resumeWorkspaceEvents } from "@/api/events";
import { onUnsavedWork, resumeBodies, unsavedWork } from "@/editor";
import { keys } from "@/api/keys";
import type { Me, SessionState, WorkspaceSummary } from "@/api/types";
import { request } from "@/api/request";
import { onSessionEnd } from "@/lib/session-end";
import { markSignedOut, markSignOutOwed, signOutOwed } from "@/lib/signed-out";
import { leaveFor, reload, type Destination } from "@/lib/leave";

import { claimBrowser, comparePerson, diskOwner, eraseLocalData, eraseMemory } from "./erase";
import { settleSignOut, startSettlingSignOut } from "./owed-sign-out";
import { isTakingOver, othersLetGo, pagesClosed, undoSignIn } from "./pages-closed";
import { queryClient } from "./query-client";
import { signInPrompt, useSessionEnded } from "./sign-in-prompt";
import { announcePerson, joinTabs } from "./tabs";

export { eraseLocalData, useSessionEnded };

/** The person this page is drawn for, or `null` when it is for nobody in particular. */
function currentPerson(): Me | null {
  const session = queryClient.getQueryData<SessionState>(keys.session);
  return session === undefined ? null : personIn(session);
}

function personIn(session: SessionState): Me | null {
  return session.state === "authenticated" ? session.me : null;
}

const idOf = (me: Me | null): string | null => me?.user_id ?? null;

/** This page has erased its person and is about to be replaced. Only a kept copy lives longer. */
let leaving = false;

/** What was last heard about the person, from another tab or a sign-in here, and how often. */
let news: { count: number; person: string | null } = { count: 0, person: null };

function hear(person: string | null): void {
  news = { count: news.count + 1, person };
}

/**
 * Notes who the browser belongs to now. The result tells later whether that has changed, and to
 * someone other than an answer from the server says. The answer is then older than the change.
 */
function watchForNews(): (answer: string | null) => boolean {
  const { count } = news;
  const owner = diskOwner();
  return (answer) => {
    const ownerNow = diskOwner();
    const heardOther = news.count !== count && news.person !== answer;
    // The disk says it a moment before the message arrives.
    return heardOther || (ownerNow !== owner && ownerNow !== answer);
  };
}

/**
 * Where every tab goes after a sign-out. `signed_out` keeps the login page from sending the person
 * straight to a single sign-on provider, which would sign them in again.
 */
const signedOut = "/login?signed_out";

/** A database can hang. The next page then finds whose the disk is, and erases it before use. */
const longestErase = 3000;

/**
 * Erases what this page holds of its person, and what the disk holds unless it is somebody else's
 * by now. Whether the disk was the person's is the answer.
 */
async function eraseMine(): Promise<boolean> {
  leaving = true;
  // Someone who signed in in another tab may have saved something already.
  const keepDisk = comparePerson(idOf(currentPerson()), diskOwner()) === "replaced";
  const timeout = new Promise((resolve) => setTimeout(resolve, longestErase));
  await Promise.race([keepDisk ? eraseMemory() : eraseLocalData(), timeout]);
  return !keepDisk;
}

/** Drops everything of this page's person and starts the app again as a new document. */
async function startAgain(at: Destination): Promise<void> {
  try {
    await eraseMine();
  } finally {
    // After the erasing, which would take the note with it. Every tab of the browser reads it,
    // those that are opened later included, until somebody signs in.
    if (at === signedOut) markSignedOut();
    leaveFor(at);
  }
}

/** For a page that is about to go: nothing it could still learn may be drawn or saved. */
const never = () => new Promise<never>(() => undefined);

async function loadSession(signal: AbortSignal): Promise<SessionState> {
  // Somebody signed out here, and the server has not heard of it. Nobody is signed in in this
  // browser then, whatever cookie it still holds, and the page is drawn for nobody at once: the
  // server is told meanwhile, and before anybody signs in.
  if (!leaving && signOutOwed()) {
    startSettlingSignOut();
    return { state: "anonymous" };
  }
  const isOutdated = watchForNews();
  // Every request has a time limit: a question that gets no answer would otherwise stay on its
  // way for ever, and nothing asks again while one is.
  const now = await request("GET /api/session", {}, signal);
  if (leaving) return never();
  const person = personIn(now);
  if (isOutdated(idOf(person))) return loadSession(signal);

  const before = currentPerson();
  if (comparePerson(idOf(before), idOf(person)) === "replaced") {
    // Unless the person is being asked about just that: then their answer decides.
    if (!isTakingOver()) void startAgain("/");
    return never();
  }
  if (person !== null) {
    await claimBrowser(person);
    if (isOutdated(person.user_id)) return loadSession(signal);
    // Said by every page that loads: a provider leads back to a new page, so a sign-in there shows
    // nowhere else, also when it was the same person's.
    announcePerson(person.user_id);
    return now;
  }
  if (before === null) return now;
  // The session ended under an open page. The page stays, with what was typed into it, and the
  // dialog above it asks to sign in again.
  signInPrompt.open();
  return { state: "authenticated", me: before };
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

/**
 * Who is using this browser, asked for and waited for. From the cache, or from the server once
 * the session was invalidated.
 *
 * Anything may invalidate the session at any time, also while it is being asked for: the request
 * on its way is then dropped for a new one, and whoever waited for it gets the new one's answer.
 * So the newest answer wins, and a dropped request is never a failure. Only on a page that is
 * about to leave is nothing asked again: its cache was emptied for good.
 */
async function askedSession(): Promise<SessionState> {
  for (;;) {
    try {
      return await queryClient.query(sessionQuery);
    } catch (error) {
      if (leaving || !(error instanceof CancelledError)) throw error;
    }
  }
}

/** How long a screen waits for a new answer about the session while it knows one. */
export const SESSION_WAIT = 2000;

/** A new answer was waited for once already, and the question for it is still on its way. */
let stillAsking = false;

/**
 * Who is using this browser, for the router before every screen.
 *
 * While nobody is known there is nobody to draw the app for: the answer is waited for, and a
 * failure is one.
 *
 * Once somebody is known, the app stays theirs. A session that was marked as out of date is asked
 * for again, as after every change to what the person may open, but a screen waits only
 * `SESSION_WAIT` for the answer, and only once for the same question. A question that fails or
 * gets no answer leaves the known session in place, and is asked again before the next screen.
 * Only an answer changes who the app is drawn for, whenever it comes: one that says the session
 * has ended opens the sign-in dialog above the page, and one that names somebody else starts
 * the app again (`loadSession`).
 */
export async function latestSession(): Promise<SessionState> {
  const known = queryClient.getQueryData(sessionQuery.queryKey);
  if (known === undefined) return askedSession();
  const fetching = queryClient.getQueryState(sessionQuery.queryKey)?.fetchStatus === "fetching";
  if (!fetching) stillAsking = false;
  const asked = askedSession().catch(() => null);
  if (stillAsking) return known;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const waited = new Promise<null>((resolve) => {
    timer = setTimeout(() => {
      stillAsking = true;
      resolve(null);
    }, SESSION_WAIT);
  });
  const answer = await Promise.race([asked, waited]);
  clearTimeout(timer);
  // Whatever the person is by now: an answer that came meanwhile has changed the cache already.
  return answer ?? queryClient.getQueryData(sessionQuery.queryKey) ?? known;
}

/**
 * The server has said that the session is over, as the workspace's socket does when it closes
 * for that reason. The dialog that asks to sign in again opens at once, above the page as it is:
 * it does not wait for the answer to who is signed in, which may fail or take long just then.
 */
export function sessionEnded(): void {
  if (leaving || currentPerson() === null) return;
  signInPrompt.open();
}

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
 * A workspace for what is drawn below it, whatever the address says: the quick switcher finds
 * the pages of the workspace used last on the screens of the account, which are in none.
 */
export const WorkspaceScope = createContext<WorkspaceSummary | null>(null);

/**
 * The workspace in the address, for screens below `/w/$slug`, or the one a `WorkspaceScope`
 * gives. One the person is not a member of shows "not found", the same as one that does not exist.
 */
export function useWorkspace(): WorkspaceSummary {
  const given = use(WorkspaceScope)?.id;
  const { slug } = useParams({ strict: false });
  const workspace = useMe().workspaces.find((one) =>
    given === undefined ? one.slug === slug : one.id === given,
  );
  if (workspace === undefined) throw notFound();
  return workspace;
}

/** The page stays, and the server is asked who is signed in before the next screen. */
async function askAnew(): Promise<void> {
  await queryClient.invalidateQueries({ queryKey: keys.session, refetchType: "none" });
}

/** The same person is back. What failed meanwhile is loaded again, and the page stays. */
function welcomeBack(): void {
  signInPrompt.signedIn();
  resumeWorkspaceEvents();
  resumeBodies();
  void queryClient.invalidateQueries();
}

/**
 * Call it with the person a sign-in, a setup or an accepted invite answered with, on the login page
 * and in the dialog alike. It tells the other tabs. For the person who was signed in before, the
 * page stays as it is; for someone else everything is erased and the app starts again at `/`.
 * The login page then calls `router.invalidate()`, which leads on to `next`.
 */
export async function completeSignIn(me: Me): Promise<void> {
  const standing = comparePerson(idOf(currentPerson()), me.user_id);
  // Another tab may have what the person before left unsaved. They are asked before it goes. If
  // the browser was this person's, it is their own, and that tab saves it now that they are back.
  const isNew = standing !== "same" && diskOwner() !== me.user_id;
  if (isNew && !(await othersLetGo())) return undoSignIn();
  hear(me.user_id);
  if (standing === "replaced") {
    announcePerson(me.user_id);
    return startAgain("/");
  }
  const isOutdated = watchForNews();
  await claimBrowser(me);
  if (isOutdated(me.user_id)) return askAnew();
  announcePerson(me.user_id);
  const session: SessionState = { state: "authenticated", me };
  queryClient.setQueryData(sessionQuery.queryKey, session);
  if (standing === "same") welcomeBack();
}

/**
 * Call it with a workspace the person just made or joined, or whose answer says something new
 * about it. It is then theirs at once, in every screen, and nobody has to ask the server who is
 * signed in. The list stays in the server's order, by name.
 */
export function addWorkspace(workspace: WorkspaceSummary): void {
  const me = currentPerson();
  if (me === null) return;
  const others = me.workspaces.filter(({ id }) => id !== workspace.id);
  const workspaces = [...others, workspace].sort((a, b) => a.name.localeCompare(b.name));
  const session: SessionState = { state: "authenticated", me: { ...me, workspaces } };
  queryClient.setQueryData(sessionQuery.queryKey, session);
}

/**
 * Signs the person out of this browser: erases its copy of their data, and loads the login page,
 * in every tab. Pages with changes that are not saved are asked about first, and the person may stay.
 *
 * The server is told on the way out and nobody waits for its answer: the person is signed out here
 * whatever it does. A note says that it is owed the news until it has answered. The login page tells
 * it again if it must, says so when it cannot, and holds every sign-in until the session is ended.
 * Only a browser that cannot keep the note waits for the answer.
 */
export async function signOut(): Promise<void> {
  // First of all: a page may hold changes that the server has not stored, and they would be gone.
  if (!(await pagesClosed())) return;
  // A disk that is somebody else's by now is theirs, and so is the session behind the cookie.
  const isMine = comparePerson(idOf(currentPerson()), diskOwner()) !== "replaced";
  // Before the other tabs hear of it: they go to the login page in their own time, maybe first.
  // Without the note they would find the session, and go straight back in: the server is told first.
  if (isMine && !markSignOutOwed()) await settleSignOut().catch(() => undefined);
  announcePerson(null);
  try {
    if (await eraseMine()) startSettlingSignOut();
  } finally {
    markSignedOut();
    leaveFor(signedOut);
  }
}

function followOtherTab(person: string | null): void {
  hear(person);
  switch (comparePerson(idOf(currentPerson()), person)) {
    case "nobody":
    case "arrived":
      // Nothing here to protect.
      void askAnew();
      break;
    case "same":
      // Every page that loads says this, so it means a sign-in only to a page that waits for one.
      if (signInPrompt.isOpen() || signInPrompt.hasEnded()) welcomeBack();
      // The dialog may have been dismissed. Without a socket that waits this does nothing.
      else {
        resumeWorkspaceEvents();
        resumeBodies();
      }
      break;
    case "gone":
      void startAgain(signedOut);
      break;
    case "replaced":
      if (!isTakingOver()) void startAgain("/");
      break;
  }
}

/**
 * Whether this browser is still `person`'s as far as anybody can tell, by what every tab reads:
 * the note of who signed in last. A page learns that it was replaced a moment after that note is
 * written, and in that moment it must send nothing of its person's any more: the cookie is
 * somebody else's.
 *
 * Only a note that names somebody else says so. A note that is missing or cannot be read says
 * nothing: storage can be blocked, full, or cleared under an open tab, and the person is signed
 * in all the same. Nor does it open anything: the note is also gone between a sign-out and the
 * next sign-in, but a tab that signs out has erased its person by then, and what it kept of them
 * has ended.
 */
export function browserBelongsTo(person: string): boolean {
  const owner = diskOwner();
  return owner === null || owner === person;
}

/** Back can bring a page out of the browser's memory as it was, after its person has left. */
function checkRestored({ persisted }: PageTransitionEvent): void {
  if (!persisted) return;
  const standing = comparePerson(idOf(currentPerson()), diskOwner());
  // The page that signed out has forgotten its person, but still shows what it showed.
  if (!leaving && standing !== "gone" && standing !== "replaced") {
    // A login page kept from before may not know who has signed in since.
    if (standing !== "same") void askAnew();
    return;
  }
  document.documentElement.hidden = true;
  reload();
}

/** Keeps this page in step with who the browser is signed in as, until the result is called. */
export function watchPerson(): () => void {
  leaving = false;
  const stop = joinTabs({ person: followOtherTab, work: unsavedWork, onWork: onUnsavedWork });
  // The socket of a page hears of the end of a session as the workspace's does.
  const stopHearing = onSessionEnd(sessionEnded);
  window.addEventListener("pageshow", checkRestored);
  return () => {
    stop();
    stopHearing();
    window.removeEventListener("pageshow", checkRestored);
  };
}
