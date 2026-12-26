import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useSyncExternalStore } from "react";

import { errorCode, errorMessage } from "@/api/errors";
import { keys } from "@/api/keys";
import { unknownOutcome } from "@/api/outcome";
import { request } from "@/api/request";
import type { Page, PageId, WorkspaceId } from "@/api/types";
import { browserBelongsTo, useMe, useWorkspace } from "@/app/session";
import { usePageAnswers, type PageAnswer } from "@/features/tree";
import { onErase } from "@/lib/erasers";
import { showToast } from "@/ui";

import { Kept } from "./kept";
import type { Save } from "./title-draft";
import { TitleSession, type Failure, type TitleSessionOptions, type Told } from "./title-session";

/** The title of every page that is being typed or is on its way, by workspace and page. */
const titles = new Kept<TitleSession>();

/** Whether what follows is set up. Erasing takes it down, and the next title sets it up again. */
let watching = false;

function hideAll(): void {
  for (const session of titles.all()) session.hide();
}

/**
 * What every kept title needs of the window, set up with the first one.
 *
 * A window that is hidden may never be shown again, and one that is closed is not: every title
 * hears of it, also one whose screen was left and that waits behind a save.
 *
 * And when the person is gone from this tab, signed out or replaced by somebody else, every title
 * ends: nothing of theirs is sent any more, by a page that is about to be replaced and whose
 * cookie may be the next person's already.
 */
function watchWindow(): void {
  if (watching) return;
  watching = true;
  const stop = new AbortController();
  window.addEventListener("pagehide", hideAll, { signal: stop.signal });
  document.addEventListener(
    "visibilitychange",
    () => {
      if (document.visibilityState === "hidden") hideAll();
    },
    { signal: stop.signal },
  );
  onErase(() => {
    stop.abort();
    watching = false;
    for (const session of titles.all()) session.end();
    titles.clear();
  });
}

/** The title was not sent: the browser is somebody else's by now. */
class NotTheirs extends Error {}

/** The server refused the title for another one, which is what the page has now. */
class TitleTaken extends Error {
  readonly theirs: string;

  constructor(theirs: string) {
    super("the page has another title by now");
    this.theirs = theirs;
  }
}

interface Sender {
  client: QueryClient;
  workspace: WorkspaceId;
  page: PageId;
  /** Whose title it is. */
  person: string;
  /** Tells the tree what came of a change. */
  watch: () => PageAnswer;
}

/**
 * Sends a title as a change of the query client, so that a session that has ended opens the
 * sign-in dialog like for any other change. Everything else that fails is the field's to say:
 * the text is in it. The answer goes to the tree at once, and to whoever asks for the page.
 *
 * It is not sent through the tree's own rename, which waits behind every earlier change to the
 * page and cannot be let go: a title has to go out in the moment the window closes. With it go
 * the titles this change knows of, and the server refuses it when another one stands there.
 */
function sender({ client, workspace, page, person, watch }: Sender): TitleSessionOptions["send"] {
  const path = { workspace_id: workspace, page_id: page };
  const took = (answer: Page, tree: PageAnswer) => {
    tree.landed(answer.node);
    client.setQueryData(keys.page(workspace, page), answer);
    return answer.node.title;
  };
  /** What the page is called now, when the server refused a title for another one. */
  const theirs = async (signal: AbortSignal) => {
    const tree = watch();
    try {
      return took(
        await request("GET /api/workspaces/{workspace_id}/pages/{page_id}", { path }, signal),
        tree,
      );
    } catch (error) {
      tree.lost();
      throw error;
    }
  };
  return async ({ title, expected }: Save, signal) => {
    if (!browserBelongsTo(person)) throw new NotTheirs();
    const tree = watch();
    const change = client.getMutationCache().build(client, {
      mutationKey: [...keys.page(workspace, page), "title"],
      mutationFn: () =>
        request(
          "PATCH /api/workspaces/{workspace_id}/pages/{page_id}",
          { path, body: { edit: "set_title", title, expected: [...expected] } },
          signal,
        ),
      meta: { handles: "form" },
    });
    try {
      return took(await change.execute(undefined), tree);
    } catch (error) {
      tree.lost();
      if (errorCode(error) !== "title_changed") throw error;
      throw new TitleTaken(await theirs(signal));
    }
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

/** Why a typed title that is handed back was not saved, in a sentence. */
function whyUnsaved({ lost, why, theirs }: Extract<Told, { what: "unsaved" }>): string {
  if (theirs !== null)
    return `Somebody else gave this page ${quoted(theirs)} as its title meanwhile.`;
  return lost ? "The server did not answer." : why;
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
        description: `You typed ${quoted(typed)}. ${whyUnsaved(told)}`,
        tone: "danger",
        timeout: 0,
        ...(typed !== "" && { action: { label: "Copy title", onClick: () => void copy(typed) } }),
      });
    }
  }
}

/** The server's words end as it wrote them. Here they stand between other sentences. */
const asSentence = (text: string) => (/[.!?]$/.test(text) ? text : `${text}.`);

/** What a failed save was. */
function failure(error: unknown): Failure {
  if (error instanceof TitleTaken) return { kind: "taken", theirs: error.theirs };
  if (error instanceof NotTheirs) {
    return { kind: "refused", why: "You are no longer signed in in this tab." };
  }
  // The rule of every change that matters here: no answer is not a refusal.
  if (unknownOutcome(error) !== null) return { kind: "lost" };
  return { kind: "refused", why: asSentence(errorMessage(error)) };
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
  const person = useMe().user_id;
  const watch = usePageAnswers();
  const key = `${workspace}/${page}`;
  const session = titles.get(key, () => {
    watchWindow();
    const send = sender({ client, workspace, page, person, watch });
    return new TitleSession(server, { send, failure, tell });
  });

  useEffect(() => {
    session.serverChanged(server);
  }, [session, server]);

  useEffect(() => {
    const release = titles.hold(key, session);
    session.join();
    return () => {
      session.leave();
      release();
    };
  }, [key, session]);

  const state = useSyncExternalStore(session.subscribe, session.state);
  return { session, state, shown: session.shown() };
}
