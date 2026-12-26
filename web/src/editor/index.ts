import { createElement, lazy, type ReactNode, Suspense, useSyncExternalStore } from "react";

import type { PageId, PresentPerson, WorkspaceId } from "@/api/types";

import type * as Code from "./editor";
import { board, isNoWork, NO_WORK, type UnsavedWork } from "./session/board";
import type { SaveState } from "./session/save-state";

/**
 * The only door to the editor. Everything behind it is one chunk of code that is fetched when a
 * page is first asked for, so nothing here may import it but through `load`.
 */

export { KeptOpen, type UnsavedWork } from "./session/board";
export type { UnsentText } from "./session/copy-offer";
export type { StopReason } from "./session/machine";
export type { SaveState } from "./session/save-state";
export type { PageBodyProps } from "./PageBody";
export type { PageDirectory, PageEntry } from "./ui/pages/directory";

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

/** The text of a page, with its skeleton until it is there. */
export const PageBody = lazy(async () => ({ default: (await load()).PageBody }));

const Notices = lazy(async () => ({ default: (await load()).Notices }));

const hasNotices = () => board.offers().length > 0 || board.leaving() !== null;

/**
 * Where unsent text is shown for copying, and where closing the pages over it is asked about. Mount
 * it once, over every screen: the page the text was typed on may not be shown any more.
 */
export function BodyNotices(): ReactNode {
  const has = useSyncExternalStore(board.subscribe, hasNotices);
  return has ? createElement(Suspense, { fallback: null }, createElement(Notices)) : null;
}

/** What a page says about its own changes. `opening` for a page that is not open. */
export function useSaveState(page: PageId): SaveState {
  return useSyncExternalStore(board.subscribe, () => board.news(page).save);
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

/**
 * Closes every page, as before signing out, once nothing is unsaved here or where `elsewhere` looks
 * (the other tabs). What is not saved is shown, with the wait for it, and the person may go all the
 * same or stay: this rejects with `KeptOpen` when they stay.
 */
export async function closeAllBodies(
  elsewhere: () => Promise<UnsavedWork> = () => Promise.resolve(NO_WORK),
): Promise<void> {
  // Without the editor this tab has nothing. Another tab may, and the question is drawn by the editor.
  if (loaded === null && isNoWork(await elsewhere())) return;
  await (await load()).pool.closeAll(elsewhere);
}

/** What this tab has that would be gone with a sign-out, for another tab that is about to sign out. */
export function unsavedWork(): UnsavedWork {
  return loaded?.pool.work() ?? NO_WORK;
}

/** The same person has signed in again: every page that waited for that goes on. */
export function resumeBodies(): void {
  loaded?.pool.resume();
}
