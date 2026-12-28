import {
  infiniteQueryOptions,
  QueryClient,
  queryOptions,
  type QueryClient as Client,
} from "@tanstack/react-query";

import { queryRetryDelay, shouldRetryQuery } from "@/api/query-retry";
import { request } from "@/api/request";
import type { PageId, PublicLinkSecret, PublicPage } from "@/api/types";

const S = "/api/shared/{secret}";

/**
 * The keys of what a visitor has read. The secret is in none of them: it is the same for as long
 * as the tab shows this link, and a key is no place for a secret.
 */
const keys = {
  /** `null`: the page that the link was made for, asked by the link alone. */
  page: (page: PageId | null) => ["visit", "page", page ?? "first"] as const,
  below: (page: PageId) => ["visit", "below", page] as const,
};

/**
 * What a visitor has read, kept in memory for as long as the tab is open and nowhere else. It is
 * not the cache of the app: that one is saved to the browser's disk and reports failures in
 * toasts, and a visitor has neither.
 *
 * The text of a page is some seconds behind the people who write it, and nothing announces a
 * change. So a page is asked for again when the visitor comes back to the tab, never on a timer.
 * A failure is tried again as everywhere: once, after as long as the server says.
 */
export function visitorClient(): Client {
  return new QueryClient({
    defaultOptions: {
      queries: {
        retry: shouldRetryQuery,
        retryDelay: queryRetryDelay,
        refetchOnWindowFocus: true,
        staleTime: 10_000,
        networkMode: "always",
      },
    },
  });
}

/**
 * A page that the link shows. Asking by the link alone counts as one more opening of it, so that
 * is done once: from then on the first page is asked for by its id, like every other.
 */
export const pageQuery = (client: Client, secret: PublicLinkSecret, page: PageId | null) =>
  queryOptions({
    queryKey: keys.page(page),
    queryFn: ({ signal }): Promise<PublicPage> => {
      const first = client.getQueryData<PublicPage>(keys.page(null));
      const page_id = page ?? first?.page.page_id ?? null;
      return page_id === null
        ? request(`GET ${S}`, { path: { secret } }, signal)
        : request(`GET ${S}/pages/{page_id}`, { path: { secret, page_id } }, signal);
    },
  });

/** Nothing comes before the first pages. */
const fromTheTop = (): PageId | null => null;

/** The pages directly below a page, in their order, in parts. Only for a link that shows them. */
export const belowQuery = (secret: PublicLinkSecret, page_id: PageId) =>
  infiniteQueryOptions({
    queryKey: keys.below(page_id),
    queryFn: ({ signal, pageParam }) =>
      request(
        `GET ${S}/pages/{page_id}/below`,
        { path: { secret, page_id }, query: { after: pageParam } },
        signal,
      ),
    initialPageParam: fromTheTop(),
    getNextPageParam: ({ next }) => next,
    select: ({ pages }) => pages.flatMap((part) => part.pages),
  });
