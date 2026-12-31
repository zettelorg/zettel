import { request } from "@/api/request";
import { onUnsavedWork, unsavedWork } from "@/editor";
import { onWake } from "@/lib/backoff";
import { elapsed } from "@/lib/elapsed";
import { reload } from "@/lib/leave";
import { dismissToast, showToast } from "@/ui";

/**
 * A tab goes on with the code that it was loaded with, and the server may be a newer one by then, which
 * says things that this code does not know. So the tab asks for the version when the connection was
 * gone, as it is while a server is updated, and when somebody comes back to it. It never loads itself
 * anew: it offers that, and only while no page has anything unsaved.
 */

/** How long the answer holds for somebody who only comes back to the tab. */
const HOLDS_MS = 60_000;

/** The version that this tab began with. It is that of the document, whatever is drawn in it. */
let begunWith: string | null = null;
/** The version of the server now, as far as this tab knows. */
let now: string | null = null;
let askedAt: number | null = null;
/** The version that was offered last, and the toast that did so. One that was put away stays away. */
let offered: { version: string; toast: string } | null = null;

const takeBack = () => {
  if (offered !== null) dismissToast(offered.toast);
  offered = null;
};

function offer(): void {
  if (now === null || now === begunWith) {
    takeBack();
    return;
  }
  const { pages, uploads } = unsavedWork();
  if (offered?.version === now || pages + uploads > 0) return;
  takeBack();
  const toast = showToast({
    title: "Zettel was updated",
    description: "Reload to use the new version. Until then, some things may not work here.",
    // If something is unsaved by the time of the press, the browser asks first.
    action: { label: "Reload", onClick: reload },
    timeout: 0,
  });
  offered = { version: now, toast };
}

/** The connection to the server is there, for the first time or again: it may be another server by now. */
export async function askVersion(): Promise<void> {
  try {
    const { version } = await request("GET /api/info", {});
    askedAt = elapsed();
    begunWith ??= version;
    now = version;
    offer();
  } catch {
    // Nobody waits for this answer. It is asked for again the next time.
  }
}

/** Offers what waited for unsaved work, and asks for whoever comes back, until the result is called. */
export function watchVersion(): () => void {
  const stop = new AbortController();
  const stopOffering = onUnsavedWork(offer);
  onWake(() => {
    if (askedAt === null || elapsed() - askedAt >= HOLDS_MS) void askVersion();
  }, stop.signal);
  return () => {
    stop.abort();
    stopOffering();
  };
}

/** Forgets every version, for a test. */
export function forgetVersion(): void {
  takeBack();
  begunWith = null;
  now = null;
  askedAt = null;
}
