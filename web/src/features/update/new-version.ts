import { request } from "@/api/request";
import { onUnsavedWork, unsavedWork } from "@/editor";
import { onWake } from "@/lib/backoff";
import { BUILD } from "@/lib/build";
import { elapsed } from "@/lib/elapsed";
import { reload } from "@/lib/leave";
import { dismissToast, showToast } from "@/ui";

/**
 * A tab goes on with the code that it was loaded with, and the server may have a newer one by then,
 * and say things that this one does not know. So the tab asks for the build that the server has
 * (`Info.ui`) when the connection is there again, which is gone while a server is updated, and when
 * somebody comes back to it. It compares that with its own, so it does not matter when it asks
 * first. It never loads itself anew: it offers that, and only while no page has anything unsaved.
 */

/** How long the answer holds for somebody who only comes back to the tab. */
const HOLDS_MS = 60_000;

/** What this tab knows of the app that the server has. */
type Served =
  /** Nobody has answered yet, or the server has none, as while one develops. */
  { is: "unknown" } | { is: "this_one" } | { is: "another"; build: string };

const servedBy = (ui: string | null): Served => {
  if (ui === null) return { is: "unknown" };
  return ui === BUILD ? { is: "this_one" } : { is: "another", build: ui };
};

let served: Served = { is: "unknown" };
let askedAt: number | null = null;
/** The build that was offered last, and the toast that did so. One that was put away stays away. */
let offered: { build: string; toast: string } | null = null;

const takeBack = () => {
  if (offered !== null) dismissToast(offered.toast);
  offered = null;
};

function offer(): void {
  if (served.is !== "another") {
    takeBack();
    return;
  }
  const { build } = served;
  const { pages, uploads } = unsavedWork();
  if (offered?.build === build || pages + uploads > 0) return;
  takeBack();
  const toast = showToast({
    title: "Zettel was updated",
    description: "Reload to use the new version. Until then, some things may not work here.",
    action: {
      label: "Reload",
      onClick: () => {
        // If something is unsaved by now, the browser asks first. Whoever stays then is offered it again.
        offered = null;
        reload();
      },
    },
    timeout: 0,
  });
  offered = { build, toast };
}

/** The connection to the server is there, for the first time or again: it may be another server by now. */
export async function askVersion(): Promise<void> {
  try {
    const { ui } = await request("GET /api/info", {});
    askedAt = elapsed();
    served = servedBy(ui);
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

/** Forgets what the server said, for a test. */
export function forgetVersion(): void {
  takeBack();
  served = { is: "unknown" };
  askedAt = null;
}
