import { QueryObserver, type QueryClient, type QueryObserverResult } from "@tanstack/react-query";

import { errorMessage } from "@/api/errors";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import { routeUrl } from "@/api/route";
import type { LinkPreview, LinkPreviewId, LinkPreviewList, PageId, WorkspaceId } from "@/api/types";

import { createStore } from "../../store";
import type { Asked, Followed, LinkShows, Try } from "./links";

/** What the server offers changes when somebody starts it anew: it is not asked with every page. */
const OFFERS_HOLD_MS = 5 * 60 * 1000;

/** What a query has, as the blocks follow it. The answer is read once for each that comes. */
function followed<Data, Answer>(
  observer: {
    subscribe: (listener: () => void) => () => void;
    getCurrentResult: () => QueryObserverResult<Data>;
  },
  read: (data: Data) => Answer,
): Followed<Asked<Answer>> {
  let from: QueryObserverResult<Data> | null = null;
  let value: Asked<Answer> = { is: "loading" };
  return {
    subscribe: (listener) => observer.subscribe(listener),
    get: () => {
      const result = observer.getCurrentResult();
      if (result === from) return value;
      const { data, isError } = result;
      const isSame = from !== null && from.data === data && from.isError === isError;
      from = result;
      if (isSame) return value;
      if (data !== undefined) value = { is: "here", value: read(data) };
      else value = { is: isError ? "failed" : "loading" };
      return value;
    },
  };
}

const byLink = (previews: readonly LinkPreview[]): ReadonlyMap<string, LinkPreview> =>
  new Map(previews.map((preview) => [preview.href, preview]));

/** One with the same link takes the place of the one that was known. */
const withPreview = (known: readonly LinkPreview[] = [], preview: LinkPreview): LinkPreview[] => [
  ...known.filter(({ href }) => href !== preview.href),
  preview,
];

/**
 * The links of a page on the server. The previews are kept below the page's own key, so that the
 * announcement that the page has changed, which the server sends when a preview has come, has them
 * read again: nothing here asks by the clock.
 */
export function pageLinks(client: QueryClient, workspace: WorkspaceId, page: PageId): LinkShows {
  const path = { workspace_id: workspace, page_id: page };
  const key = keys.linkPreviews(workspace, page);
  const offers = new QueryObserver(client, {
    queryKey: keys.info,
    queryFn: ({ signal }) => request("GET /api/info", {}, signal),
    staleTime: OFFERS_HOLD_MS,
  });
  const previews = new QueryObserver(client, {
    queryKey: key,
    queryFn: async ({ signal }) => {
      const all: LinkPreview[] = [];
      let after: LinkPreviewId | null = null;
      do {
        // Each part names the preview that the next one starts after.
        const part: LinkPreviewList = await request(
          "GET /api/workspaces/{workspace_id}/pages/{page_id}/link-previews",
          { path, query: { after } },
          signal,
        );
        all.push(...part.previews);
        after = part.next;
      } while (after !== null);
      return all;
    },
  });
  const tries = createStore<ReadonlyMap<string, Try>>(new Map());
  const tried = (href: string, outcome: Try | null) => {
    const next = new Map(tries.get());
    if (outcome === null) next.delete(href);
    else next.set(href, outcome);
    tries.set(next);
  };
  return {
    offers: followed(offers, ({ link_previews, embeds }) => ({ link_previews, embeds })),
    previews: followed(previews, byLink),
    tries,
    again: () => {
      if (offers.getCurrentResult().isError) void offers.refetch();
      if (previews.getCurrentResult().isError) void previews.refetch();
    },
    ask: (href) => {
      if (tries.get().get(href)?.is === "asking") return;
      tried(href, { is: "asking" });
      request("POST /api/workspaces/{workspace_id}/pages/{page_id}/link-previews", {
        path,
        body: { href },
      }).then(
        (preview) => {
          client.setQueryData<LinkPreview[]>(key, (known) => withPreview(known, preview));
          tried(href, null);
        },
        (error: unknown) => tried(href, { is: "refused", words: errorMessage(error) }),
      );
    },
    picture: (file) =>
      routeUrl("GET /api/workspaces/{workspace_id}/pages/{page_id}/files/{file_id}", {
        path: { ...path, file_id: file },
        query: { disposition: "inline" },
      }).url,
  };
}
