import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useSyncExternalStore } from "react";

import { errorMessage } from "@/api/errors";
import { keys } from "@/api/keys";
import { unknownOutcome } from "@/api/outcome";
import { request } from "@/api/request";
import type { PageId, WorkspaceId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { showToast } from "@/ui";

import { Kept } from "./kept";
import { TitleSession, type TitleSessionOptions, type Told } from "./title-session";

/** The title of every page that is being typed or is on its way, by workspace and page. */
const titles = new Kept<TitleSession>();

/**
 * Sends a title as a change of the query client, so that a session that has ended opens the
 * sign-in dialog like for any other change. Everything else that fails is the field's to say:
 * the text is in it. The tree hears of the new title from the workspace's connection, like of
 * anybody's change. It is not sent through the tree's own rename, which waits behind every
 * earlier change to the page and cannot be let go: a title has to go out in the moment the
 * window closes.
 */
function sender(
  client: QueryClient,
  workspace: WorkspaceId,
  page: PageId,
): TitleSessionOptions["send"] {
  return async (title, signal) => {
    const change = client.getMutationCache().build(client, {
      mutationKey: [...keys.page(workspace, page), "title"],
      mutationFn: () =>
        request(
          "PATCH /api/workspaces/{workspace_id}/pages/{page_id}",
          { path: { workspace_id: workspace, page_id: page }, body: { edit: "set_title", title } },
          signal,
        ),
      meta: { handles: "form" },
    });
    const answer = await change.execute(undefined);
    client.setQueryData(keys.page(workspace, page), answer);
    return answer.node.title;
  };
}

const quoted = (title: string) => (title === "" ? "no title at all" : `“${title}”`);

async function copy(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    showToast({ title: "Title copied" });
  } catch {
    // The browser refuses, as one does on a page that is not served over HTTPS: the text is
    // put where it can be marked and copied by hand.
    showToast({ title: "Copy it from here", description: text, timeout: 0 });
  }
}

/** Says what the field cannot say, because it is gone or because it is about somebody else. */
function tell(told: Told): void {
  switch (told.what) {
    case "replaced":
      showToast({
        title: "Your title replaced another one",
        description: `Somebody gave this page ${quoted(told.theirs)} as its title while you were typing.`,
        timeout: 10_000,
      });
      return;
    case "unsaved": {
      const typed = told.title.trim();
      // What was typed is never dropped without a word. It stays here until it is dismissed.
      showToast({
        title: told.lost ? "We don't know if your title was saved" : "Your title was not saved",
        description: `You typed ${quoted(typed)}. ${told.lost ? "The server did not answer." : told.why}`,
        tone: "danger",
        timeout: 0,
        ...(typed !== "" && { action: { label: "Copy title", onClick: () => void copy(typed) } }),
      });
    }
  }
}

/** The server's words end as it wrote them. Here they stand between other sentences. */
const asSentence = (text: string) => (/[.!?]$/.test(text) ? text : `${text}.`);

/** What a failed save was: no answer at all, or a refusal with the server's reason. */
function failure(error: unknown): { lost: boolean; why: string } {
  return unknownOutcome(error) === null
    ? { lost: false, why: asSentence(errorMessage(error)) }
    : { lost: true, why: "" };
}

/**
 * The title of `page` while it can be typed over. `server` is the title as the tree has it. The
 * result holds what the field shows, and the session to tell about keys, focus and input methods.
 *
 * There is one session for a page, kept outside this component until everything typed is saved
 * or handed back. So leaving the page sends what was typed and loses nothing, and whoever comes
 * back before that is done goes on from the same text.
 */
export function useTitle(page: PageId, server: string) {
  const client = useQueryClient();
  const { id: workspace } = useWorkspace();
  const key = `${workspace}/${page}`;
  const session = titles.get(
    key,
    () => new TitleSession(server, { send: sender(client, workspace, page), failure, tell }),
  );

  useEffect(() => {
    session.serverChanged(server);
  }, [session, server]);

  useEffect(() => {
    const release = titles.hold(key, session);
    session.join();
    // A window that is hidden may never be shown again, and one that is closed is not.
    const stop = new AbortController();
    const hide = () => session.hide();
    window.addEventListener("pagehide", hide, { signal: stop.signal });
    document.addEventListener(
      "visibilitychange",
      () => {
        if (document.visibilityState === "hidden") hide();
      },
      { signal: stop.signal },
    );
    return () => {
      stop.abort();
      session.leave();
      release();
    };
  }, [key, session]);

  const state = useSyncExternalStore(session.subscribe, session.state);
  return { session, state, shown: session.shown() };
}
