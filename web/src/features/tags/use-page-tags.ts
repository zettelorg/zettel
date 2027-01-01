import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useReducer, useRef, useState } from "react";

import { parseId } from "@/api/boundary";
import { ApiError } from "@/api/errors";
import { keys } from "@/api/keys";
import { itemsOf } from "@/api/list";
import { request } from "@/api/request";
import type { PageId, Tag, TagId, TagsOfPage, WorkspaceId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { holdWork } from "@/editor";
import { refusals, useChange, type Added } from "@/features/changes";
import { randomUuid } from "@/lib/random-uuid";

import { alike, sameName } from "./names";
import type { May, Offer } from "./offers";
import { pageTagsQuery, tagsQuery } from "./queries";
import { nothingPending, pendingStep, shownTags, type ShownTag } from "./shown";

const W = "/api/workspaces/{workspace_id}";
const TAG = `${W}/pages/{page_id}/tags/{tag_id}`;

/** An id for a tag that is being made: only this screen knows it, until the server gives a real one. */
function draftId(): TagId {
  const id = parseId("TagId", randomUuid());
  if (id === null) throw new Error("a random UUID is no id");
  return id;
}

/** A tag to put on a page, and whether it was made for that. */
interface Made {
  tag: Tag;
  isNew: boolean;
}

/**
 * Makes a tag. When somebody made one of that name in the same moment, theirs is the one that
 * was meant, and it is looked up instead of saying that the name is taken.
 */
async function make(
  workspace_id: WorkspaceId,
  { name, color }: Extract<Offer, { kind: "new" }>,
): Promise<Made> {
  const path = { workspace_id };
  try {
    return { tag: await request(`POST ${W}/tags`, { path, body: { name, color } }), isNew: true };
  } catch (error) {
    const isTaken = error instanceof ApiError && error.code === "conflict";
    if (!isTaken || error.body?.field !== "name") throw error;
    const found = await itemsOf(request(`GET ${W}/tags`, { path, query: { name } }));
    // The server has said that there is one. Its rules for letters decide which, not ours.
    const theirs =
      found.find((tag) => sameName(tag.name, name)) ?? found.find((tag) => alike(tag.name, name));
    if (theirs === undefined) throw error;
    return { tag: theirs, isNew: false };
  }
}

const known = refusals(
  ["not_found", "This tag does not exist any more."],
  ["forbidden", "You may not change the tags of this page."],
  ["page_trashed", "The page is in the trash."],
);

interface Adding {
  key: number;
  offer: Offer;
  /** What is shown at once: the tag itself, or a stand-in for one that is being made. */
  tag: Tag;
  /** What the tab calls it while it is not stored: closing the tab asks first. */
  work: string;
}

interface Removing {
  key: number;
  tag: Tag;
}

export interface PageTags {
  /** The tags to draw, changes that are on their way included. */
  shown: readonly ShownTag[];
  /** Every tag the person knows, to choose from. Empty until they are loaded. */
  all: readonly Tag[];
  may: May;
  /** What a screen reader is told once a change has been made. */
  said: string;
  /** Something newer is said in its place: it is not said again afterwards. */
  hush: () => void;
  add: (offer: Offer) => void;
  remove: (tag: Tag) => void;
  failures: readonly { row: string; message: string }[];
  /** The person goes on: what failed before is said no longer. */
  forget: () => void;
  /**
   * The page's tags could not be loaded, which is not the same as there being none: nothing is
   * shown in their place, and nothing is added to what nobody knows. `null` while they are known.
   */
  failed: { retry: () => void; retrying: boolean } | null;
}

/**
 * The tags of a page, and the changes to them. `ended` is told what became of a new
 * tag, by its name, for the field where somebody typed it. A change is on screen from the moment it is made,
 * and is sent after those before it, in their order. When the server refuses, it is taken back
 * on screen and said. What the server says in between never undoes one that is still on its way.
 */
export function usePageTags(
  page: PageId,
  editable: boolean,
  ended: (name: string, how: Added) => void,
): PageTags {
  const workspace = useWorkspace();
  const client = useQueryClient();
  const onPage = useQuery(pageTagsQuery(workspace.id, page));
  const all = useQuery({ ...tagsQuery(workspace.id), enabled: editable });
  const [pending, step] = useReducer(pendingStep, nothingPending);
  const [said, setSaid] = useState("");
  const lastKey = useRef(0);
  const onTheirWay = useRef(0);
  /** The real id of each tag that was made here, by the one it was first drawn under. */
  const realIds = useRef(new Map<TagId, TagId>());

  const shown = shownTags(onPage.data ?? [], pending);
  // The order that is on screen is kept, so that no tag moves when the server lists them by name.
  // This draws nothing anew while the order is the same: the step then answers with what it got.
  const drawn = { type: "shown", ids: shown.map(({ tag }) => tag.id) } as const;
  if (pendingStep(pending, drawn) !== pending) step(drawn);

  const queryKey = keys.pageTags(workspace.id, page);
  /** Writes a confirmed change into the answer that is kept, past any answer that is on its way. */
  const confirm = async (key: number, change: (now: Tag[]) => Tag[]) => {
    if (client.getQueryData(queryKey) === undefined) {
      // Nothing is known of the page's tags yet, and the change alone is not all of them: they are
      // asked for, and the change stays laid over what is shown until they are there.
      await client.refetchQueries({ queryKey, exact: true });
    } else {
      await client.cancelQueries({ queryKey });
      client.setQueryData<Tag[]>(queryKey, (now) => (now === undefined ? now : change(now)));
    }
    step({ type: "over", key });
  };
  const begun = () => {
    onTheirWay.current += 1;
  };
  /** Asks the server again once nothing is on its way: before that, its answer would be old. */
  const settled = () => {
    onTheirWay.current -= 1;
    if (onTheirWay.current > 0) return undefined;
    return client.invalidateQueries({ queryKey: keys.tags(workspace.id) });
  };
  const path = (tag_id: TagId) => ({ workspace_id: workspace.id, page_id: page, tag_id });
  const scope = `tags-of-${page}`;

  const adding = useChange<Adding, Made>({
    scope,
    row: ({ tag }) => `add ${tag.name}`,
    notDone: ({ tag }) => `“${tag.name}” was not added.`,
    unknown: ({ tag }) => `We don't know if “${tag.name}” was added.`,
    known: () => known,
    early: ({ key, offer, tag, work }) => {
      begun();
      holdWork(work, { page, text: tag.name });
      step({ type: "add", key, tag, provisional: offer.kind === "new" });
      return Promise.resolve(() => step({ type: "over", key }));
    },
    send: async ({ key, offer, tag }) => {
      const made = offer.kind === "new" ? await make(workspace.id, offer) : { tag, isNew: false };
      if (made.tag.id !== tag.id) {
        realIds.current.set(tag.id, made.tag.id);
        step({ type: "made", key, tag: made.tag });
      }
      await request(`PUT ${TAG}`, { path: path(made.tag.id) });
      return made;
    },
    done: async ({ tag, isNew }, { key }) => {
      await confirm(key, (now) => (now.some(({ id }) => id === tag.id) ? now : [...now, tag]));
      setSaid(isNew ? `Made the tag ${tag.name} and added it.` : `Added the tag ${tag.name}.`);
    },
    settled: (_made, error, { offer, work }) => {
      holdWork(work, null);
      if (offer.kind === "new") ended(offer.name, error === null ? "added" : "not_added");
      return settled();
    },
  });

  const removing = useChange<Removing, TagsOfPage>({
    scope,
    row: ({ tag }) => `remove ${tag.name}`,
    notDone: ({ tag }) => `“${tag.name}” was not removed.`,
    unknown: ({ tag }) => `We don't know if “${tag.name}” was removed.`,
    known: () => known,
    early: ({ key, tag }) => {
      begun();
      step({ type: "remove", key, id: tag.id });
      return Promise.resolve(() => step({ type: "over", key }));
    },
    // By the time this is sent, a tag that was being made has its real id.
    send: ({ tag }) =>
      request(`DELETE ${TAG}`, { path: path(realIds.current.get(tag.id) ?? tag.id) }),
    done: async (_answer, { key, tag }) => {
      const gone = new Set([tag.id, realIds.current.get(tag.id)]);
      await confirm(key, (now) => now.filter(({ id }) => !gone.has(id)));
      setSaid(`Removed the tag ${tag.name}.`);
    },
    settled,
  });

  const nextKey = () => {
    lastKey.current += 1;
    return lastKey.current;
  };
  return {
    shown,
    all: all.data ?? [],
    may: workspace.role === "guest" ? "choose" : "make",
    said,
    hush: () => setSaid(""),
    add: (offer) => {
      const tag =
        offer.kind === "tag" ? offer.tag : { id: draftId(), name: offer.name, color: offer.color };
      adding.mutate({ key: nextKey(), offer, tag, work: `tag:${randomUuid()}` });
    },
    remove: (tag) => removing.mutate({ key: nextKey(), tag }),
    failures: [...adding.failures, ...removing.failures],
    forget: () => {
      adding.forget();
      removing.forget();
    },
    failed:
      onPage.data === undefined && onPage.error !== null
        ? { retry: () => void onPage.refetch(), retrying: onPage.isRefetching }
        : null,
  };
}
