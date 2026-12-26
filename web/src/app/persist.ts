import { CacheKeeper } from "./cache-keeper";
import { queryClient } from "./query-client";
import { sessionQuery } from "./session";
import { signInPrompt } from "./sign-in-prompt";

/**
 * The app's own copy on this browser's disk: `cache-keeper.ts` says what is kept and whose it is,
 * `persist-store.ts` how it lies there.
 */

function slugInAddress(): string | null {
  const slug = /^\/w\/([^/]+)/.exec(window.location.pathname)?.[1];
  return slug === undefined ? null : decodeURIComponent(slug);
}

/**
 * The session that was read back is as old as its copy. The server is asked, and the page goes on
 * meanwhile. If the session has ended, the sign-in dialog opens above the page, as it does for a
 * page that was open all along; a server that cannot be reached answers nothing, and the copy is
 * then all there is.
 */
function confirmSession(): void {
  void queryClient.query({ ...sessionQuery, staleTime: 0 }).catch(() => undefined);
}

const keeper = new CacheKeeper({
  client: queryClient,
  slugInAddress,
  confirm: confirmSession,
  ended: signInPrompt.hasEnded,
});

/**
 * Call it before the first question of who is signed in, and wait for it: the answer may be on
 * this browser's disk. The first call reads the copy back and starts the saving; every later one
 * has nothing left to wait for.
 */
export function restoreCache(): Promise<void> {
  return keeper.start();
}

/**
 * Erases every copy on this browser's disk. For an answer that the account is disabled, wherever
 * it arrives: the pages are no longer theirs to read.
 */
export function forgetCopies(): Promise<void> {
  return keeper.forgetAll();
}
