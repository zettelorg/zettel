import { useEffect, useState, useSyncExternalStore } from "react";

import type { PageId } from "@/api/types";
import { unknownOutcome } from "@/features/sharing";
import { useTreeActions } from "@/features/tree";
import { showToast } from "@/ui";

import { shownTitle } from "./title-draft";
import { TitleSession } from "./title-session";

/** Tells the session when the window is left: a tab that is hidden may never be shown again. */
function watchWindow(session: TitleSession): () => void {
  const stop = new AbortController();
  const leave = () => session.leave();
  window.addEventListener("pagehide", leave, { signal: stop.signal });
  document.addEventListener(
    "visibilitychange",
    () => {
      if (document.visibilityState === "hidden") leave();
    },
    { signal: stop.signal },
  );
  return () => stop.abort();
}

/**
 * The title of `page` while it can be typed over. `server` is the title as the tree has it, which
 * already shows what this browser sent and the server has not answered. The result holds what the
 * field shows, and the session to tell about keys, focus and input methods.
 *
 * A rename goes through the tree's own action, so the sidebar shows it in the same moment, and
 * renames of one page are sent in the order they were made.
 */
export function useTitle(page: PageId, server: string) {
  const { rename } = useTreeActions();
  // One session for as long as the field is drawn: it is drawn anew for another page.
  const [session] = useState(
    () =>
      new TitleSession(server, {
        rename: (title) => rename.mutateAsync({ page, title }),
        // The rule of every change that matters here: no answer is not a refusal.
        lost: (error) => unknownOutcome(error) !== null,
        replaced: (theirs) => {
          showToast({
            title: "Your title replaced another one",
            description: `Somebody ${theirs === "" ? "took the title of this page away" : `renamed this page to “${theirs}”`} while you were typing.`,
            timeout: 10_000,
          });
        },
      }),
  );

  useEffect(() => {
    session.serverChanged(server);
  }, [session, server]);

  // Leaving the page for another screen sends what was typed at once, and so does leaving the window.
  useEffect(() => {
    const unwatch = watchWindow(session);
    return () => {
      unwatch();
      session.leave();
    };
  }, [session]);

  const state = useSyncExternalStore(session.subscribe, session.state);
  return { session, state, shown: shownTitle(state, server) };
}
