import type { QueryClient } from "@tanstack/react-query";

import { behaviourOf, errorCode, errorMessage } from "@/api/errors";
import { problemOf } from "@/api/form-problem";
import { keys } from "@/api/keys";
import { UNKNOWN, wasRefused } from "@/api/outcome";
import { request } from "@/api/request";
import { ownSpace, spacesQuery } from "@/api/spaces";
import type { ApiErrorCode, Block, PageId, UserId, WorkspaceSummary } from "@/api/types";

import type { Begun, Draft } from "./draft";
import { isBlank, isTextOf, mustFit, NotSaved, paragraphsOf, textOf, titleOf } from "./note";

/** A note that is a page now. */
export interface Saved {
  workspace: WorkspaceSummary;
  page: PageId;
  title: string;
}

export interface Saving {
  client: QueryClient;
  me: UserId;
  /** Where the note goes: the workspace of the page that was begun, if there is one. */
  workspace: WorkspaceSummary;
  draft: Draft;
  /** Told of the page as soon as it is there, before its text is sent, and when it is gone. */
  keep: (begun: Begun | null) => void;
}

/**
 * Makes the page in the private space of the person. Only this decides where a note goes: the
 * space is found among those the server lists for them, and is theirs by its owner.
 */
async function begin({ client, me, workspace, draft }: Saving): Promise<Begun> {
  // What the screen was told when it opened, unless a refusal has marked that as out of date.
  const known = { ...spacesQuery(workspace.id), staleTime: Infinity };
  const spaces = await client.query(known).catch((error: unknown) => {
    // Only a question, so nothing was made.
    throw new NotSaved(errorMessage(error));
  });
  const space = ownSpace(spaces, me);
  if (space === undefined) throw new NotSaved("You have no private space in this workspace.");
  try {
    const made = await request("POST /api/workspaces/{workspace_id}/pages", {
      path: { workspace_id: workspace.id },
      body: {
        parent: { in: "space", space_id: space.id },
        order: { to: "last" },
        title: titleOf(draft),
        icon: null,
      },
    });
    return { workspace: workspace.id, page: made.node.id, title: made.node.title, sent: [] };
  } catch (error) {
    // The space may be another one by now: the next try asks.
    void client.invalidateQueries({ queryKey: keys.spaces(workspace.id) });
    throw error;
  }
}

/** With these the server says that a page takes no text, now or later. */
const gone: ReadonlySet<ApiErrorCode> = new Set(["not_found", "page_trashed", "forbidden"]);

/** The page of a note has a text that is not the note's: somebody has written in it meanwhile. */
class OtherText extends Error {}

/** As many of the texts that were sent are kept. With an older one the page is taken for another's. */
const SENT_KEPT = 4;

/** Whether what a page holds is the note's to put its text over: nothing, or a text of its own. */
function isOwn(there: readonly Block[], { sent }: Begun): boolean {
  return isBlank(there) || sent.some((text) => isTextOf(there, paragraphsOf(text)));
}

/**
 * Puts the text into the page of a note. The page is read first, always. One of an earlier try may
 * have that try's text. And one that this try was given can be older than it looks: when the answer
 * to an earlier request got lost, the server gives the page that it made then (`namedOnce`), and
 * whoever went to look for it may have written in it. If the note is there as it is now, nothing is sent. If something is there that the note never
 * sent, the page is left as it is.
 */
async function putText({ draft, keep }: Saving, begun: Begun, blocks: Block[]): Promise<void> {
  const path = { workspace_id: begun.workspace, page_id: begun.page };
  const there = await request("GET /api/workspaces/{workspace_id}/pages/{page_id}/body", { path });
  if (isTextOf(there.blocks, blocks)) return;
  if (!isOwn(there.blocks, begun)) throw new OtherText();
  // Kept before it is sent: it may arrive without anybody hearing of it.
  const sent = [...begun.sent.filter((text) => text !== draft.text), draft.text];
  keep({ ...begun, sent: sent.slice(-SENT_KEPT) });
  await request("PUT /api/workspaces/{workspace_id}/pages/{page_id}/body", {
    path,
    body: textOf(blocks, there.version),
  });
}

/** What became of the page of a note, when the server would not take its text for good. */
function lostPage(error: unknown, { title }: Begun): NotSaved | null {
  const code = errorCode(error);
  if (code !== null && gone.has(code)) {
    return new NotSaved(
      "The page that was made for this note is gone. Save again to make a new one.",
    );
  }
  if (error instanceof OtherText || code === "body_changed") {
    const page = title === "" ? "The page that was made for this note" : `The page “${title}”`;
    return new NotSaved(
      `${page} has another text by now, and was left as it is. Save again to make a new page.`,
    );
  }
  return null;
}

/**
 * Saves a note as a page: the page with its title first, then its text. The server has no single
 * request for both, so the page is kept in mind between the two (`keep`), and whoever saves again
 * after the second one failed puts the text into that page and makes no second one.
 */
export async function saveNote(saving: Saving): Promise<Saved> {
  const { workspace, draft, keep } = saving;
  const blocks = paragraphsOf(draft.text);
  mustFit(blocks);
  const begun = draft.begun ?? (await begin(saving));
  keep(begun);
  // A page that was made just now needs no text to be a title alone. One of an earlier try may have
  // that try's text, which goes when the note has none any more.
  if (blocks.length > 0 || draft.begun !== null) {
    try {
      await putText(saving, begun, blocks);
    } catch (error) {
      const lost = lostPage(error, begun);
      if (lost === null) throw error;
      // The next try makes a new page.
      keep(null);
      throw lost;
    }
  }
  return { workspace, page: begun.page, title: begun.title };
}

/** Why a note was not saved, or may not be, in words for the person who wrote it. */
export function whyNot(error: unknown, begun: boolean): string {
  if (error instanceof NotSaved) return error.message;
  if (begun) {
    return "The page was made, but its text may not be in it yet. Save again to put it there.";
  }
  if (errorCode(error) === "already_done") {
    return "Not saved again. A page was made for this note when you saved it before: look for it in your private space, it may have no text yet. Save once more to make another page.";
  }
  if (behaviourOf(error) === "sign_in") return "Not saved. Sign in again, and then save.";
  if (wasRefused(error)) return `Not saved. ${problemOf(error, { inputs: {} })?.message ?? ""}`;
  return `${UNKNOWN} Save again: the note is not there twice then.`;
}
