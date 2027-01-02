import { createElement, lazy, type ReactNode, Suspense, useSyncExternalStore } from "react";

import type { PageId, PresentPerson, WorkspaceId } from "@/api/types";
import { later } from "@/lib/later";
import { Lost } from "@/ui";

import type { CommentFieldProps } from "./comment/CommentField";
import type * as Code from "./editor";
import type { PageBodyProps } from "./PageBody";
import {
  board,
  type Elsewhere,
  isNoWork,
  NOWHERE,
  type UnsavedWork,
  type WayOut,
} from "./session/board";
import type { SaveState } from "./session/save-state";
import { askPlainly, eraseWithTheRest, inTime, workHeld } from "./session/without-editor";

/**
 * The only door to the editor. Everything behind it is one chunk of code that is fetched when a
 * page is first asked for, so nothing here may import it but through `load`.
 */

export type { CommentFieldProps } from "./comment/CommentField";
export type { Opening } from "./comment/opening";
export { KeptOpen, type Elsewhere, type UnsavedWork } from "./session/board";
export type { UnsentText } from "./session/copy-offer";
export type { StopReason } from "./session/machine";
export type { SaveState } from "./session/save-state";
export type { PageBodyProps } from "./PageBody";
export type { Maker } from "./session/view";
export type {
  AskedBy,
  CommentedText,
  Doing,
  MarkedWords,
  ShownThreads,
  TextComments,
  WordsLook,
} from "./ui/comments/talk";
export type { HelpStanding, HelpText, Running, Suggestion, TextHelp, Wish } from "./ui/help/talk";
export type { PageDirectory, PageEntry } from "./ui/pages/directory";
export type { DatabasePlace, DatabasePlaces } from "./ui/rows/places";
export type { PeopleDirectory, PersonEntry } from "./ui/people/directory";
export type { Asked as AskedOfServer, Followed, LinkSource } from "./ui/shown/link/links";

type Chunk = typeof Code;

let loaded: Chunk | null = null;
let loading: Promise<Chunk> | null = null;

/** Fetches the editor once. A fetch that failed is tried again by whoever asks next. */
function load(): Promise<Chunk> {
  loading ??= import("./editor").then(
    (chunk) => {
      loaded = chunk;
      return chunk;
    },
    (error: unknown) => {
      loading = null;
      throw error;
    },
  );
  return loading;
}

const unseen = () => undefined;

/** Fetches the code of the editor ahead of the first page, when the app has nothing else to do. */
export function loadEditor(): void {
  void load().catch(unseen);
}

const useEditor = later(load);

/** The text of a page, with its skeleton until it is there. If the editor does not come, the rest of the page is there all the same. */
export function PageBody(props: PageBodyProps): ReactNode {
  const code = useEditor();
  if (code.is === "here") return createElement(code.parts.PageBody, props);
  return code.is === "lost"
    ? createElement(Lost, { code, children: "The text of this page could not be loaded." })
    : null;
}

const commentParts = () => import("./comment/parts");
const useField = later(commentParts);

/**
 * The field that a comment is written in, with `waiting` in its place until its code is there. It
 * is fetched when a field is first shown, and the editor with it if no page has asked for that.
 */
export function CommentField({
  waiting,
  ...props
}: CommentFieldProps & { waiting: ReactNode }): ReactNode {
  const code = useField();
  if (code.is === "here") return createElement(code.parts.CommentField, props);
  return code.is === "lost"
    ? createElement(Lost, { code, children: "The field could not be loaded." })
    : waiting;
}

/** Fetches the code of that field ahead, where somebody may write soon: no key waits for it then. */
export function loadCommentField(): void {
  void commentParts().catch(unseen);
}

// Both show what the editor has said, so it is here by then.
const Notices = lazy(async () => ({ default: (await load()).Notices }));
const Questions = lazy(async () => ({ default: (await load()).Questions }));

const hasOffers = () => board.offers().length > 0;
const isAsking = () => board.leaving() !== null;

/**
 * Where unsent text is shown for copying. Mount it once above the screens of somebody who is signed
 * in: the page the text was typed on may not be shown any more.
 */
export function BodyNotices(): ReactNode {
  const has = useSyncExternalStore(board.subscribe, hasOffers);
  return has ? createElement(Suspense, { fallback: null }, createElement(Notices)) : null;
}

/**
 * Where the person is asked before what is unsaved goes from the browser. Mount it once over the
 * whole app, the screens for signing in included.
 */
export function BodyQuestions(): ReactNode {
  const has = useSyncExternalStore(board.subscribe, isAsking);
  return has ? createElement(Suspense, { fallback: null }, createElement(Questions)) : null;
}

/** What a page says about its own changes. `opening` for a page that is not open. */
export function useSaveState(page: PageId): SaveState {
  return useSyncExternalStore(board.subscribe, () => board.news(page).save);
}

/** The same for whoever is no component. */
export const saveStateOf = (page: PageId): SaveState => board.news(page).save;

/** The editor asks for all of it. Until it is there, or if it never comes, this does, so that the tab does not go with such words. */
function askAlone(event: BeforeUnloadEvent): void {
  if (loaded === null && !isNoWork(unsavedWork())) event.preventDefault();
}

/**
 * Words of the person that are not stored and are in no document of the editor: the browser and the sign-out ask about
 * them as about unsaved text. `null`: there are none under that name any more.
 */
export function holdWork(name: string, words: { page: PageId; text: string } | null): void {
  window.addEventListener("beforeunload", askAlone);
  eraseWithTheRest();
  board.hold(name, words && { ...words, others: 0 });
}

/** Who else has the page open, each person once. */
export function usePresence(page: PageId): readonly PresentPerson[] {
  return useSyncExternalStore(board.subscribe, () => board.news(page).present);
}

/** Opens a page ahead of its screen, when somebody points at a link to it. */
export function prefetchBody(workspace: WorkspaceId, page: PageId): void {
  void load()
    .then(({ pool }) => pool.prefetch(workspace, page))
    .catch(unseen);
}

const nowhere = (): Promise<Elsewhere> => Promise.resolve(NOWHERE);

const isClear = (there: Elsewhere): boolean => isNoWork(there) && there.silent === 0;

/**
 * Lets the person go the way they asked for once nothing is unsaved, in this tab or another one, or they say so: it rejects with
 * `KeptOpen` when they stay. The editor asks (`byEditor`), which has the pages and a dialog with the words. If it does not come,
 * the browser does: nobody loses anything unasked, and nobody has to stay because a file is missing.
 */
async function letGo(
  way: WayOut,
  elsewhere: () => Promise<Elsewhere>,
  byEditor: (pool: Chunk["pool"]) => Promise<void>,
): Promise<void> {
  if (loaded === null && isNoWork(unsavedWork()) && isClear(await elsewhere())) return;
  const code = loaded ?? (await inTime(load()));
  await (code === null ? askPlainly(way, elsewhere) : byEditor(code.pool));
}

/**
 * Closes every page, as before signing out, once nothing is unsaved here or where `elsewhere` looks
 * (the other tabs). What is not saved is shown, with the wait for it, and the person may go all the
 * same or stay: this rejects with `KeptOpen` when they stay.
 */
export async function closeAllBodies(elsewhere: () => Promise<Elsewhere> = nowhere): Promise<void> {
  await letGo("sign_out", elsewhere, (pool) => pool.closeAll(elsewhere));
}

/**
 * Somebody else is about to sign in at this browser, or the person to delete their account. If a tab
 * has something unsaved, they are asked: this rejects with `KeptOpen` when they do not go on. Every
 * page stays open.
 */
export async function askBefore(
  way: Exclude<WayOut, "sign_out">,
  elsewhere: () => Promise<Elsewhere>,
): Promise<void> {
  await letGo(way, elsewhere, (pool) => pool.leave(way, elsewhere));
}

/** What this tab has that would be gone with a sign-out, for another tab that asks. */
export function unsavedWork(): UnsavedWork {
  return loaded?.pool.work() ?? workHeld();
}

/** Calls back whenever what `unsavedWork` says may have changed. */
export const onUnsavedWork = (listener: () => void): (() => void) => board.subscribe(listener);

/**
 * Opens a page anew that has stopped, when what stopped it is over: its text was recovered, say.
 * Whoever looks at it sees the new one, without the window being loaded again. `false` when nothing
 * was done: the page has not stopped, or it holds words that are not saved and were not put away,
 * which would be gone. Loading the window anew asks about those.
 */
export function reopenBody(workspace: WorkspaceId, page: PageId): boolean {
  return loaded?.pool.reopen(workspace, page) ?? false;
}

/**
 * The person has dealt with what a stopped page holds unsaved: copied it, or said that they do not
 * need it. Its offer is put away, so that `reopenBody` opens the page anew, and the browser asks
 * no more about it before the tab goes. An older offer of the same page, of a document that was
 * given up before it stopped, stays. It does nothing for a page that has not stopped.
 */
export function putAwayUnsent(page: PageId): void {
  loaded?.pool.putAway(page);
}

/** The same person has signed in again: every page that waited for that goes on. */
export function resumeBodies(): void {
  loaded?.pool.resume();
}
