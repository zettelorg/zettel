import { Button } from "@/ui";

/** One part of a long list, newest first, as the server sends it. */
export interface Part<Entry, Id> {
  entries: Entry[];
  /** Where the next part starts; `null` on the last one. */
  next: Id | null;
}

/**
 * For `useInfiniteQuery` over such a list: where the next part starts, and the parts joined as
 * one list. The hook itself is written out where the list is asked for, because its types cannot
 * be worked out for an id that is not known yet.
 *
 *     useInfiniteQuery({ …, initialPageParam: newest, getNextPageParam: nextPart, select: joined })
 */
export function nextPart<Id>(last: Part<unknown, Id>): Id | undefined {
  return last.next ?? undefined;
}

export function joined<Entry>({ pages }: { pages: readonly Part<Entry, unknown>[] }): Entry[] {
  return pages.flatMap((page) => page.entries);
}

/** What `LoadMore` needs of the request behind a long list. */
export interface Paged {
  data: readonly unknown[] | undefined;
  hasNextPage: boolean;
  isFetchingNextPage: boolean;
  fetchNextPage: () => unknown;
}

/** "Load more" below a long list while there are older entries, and then that this is all. */
export function LoadMore({ of }: { of: Paged }) {
  const complete = of.data !== undefined && of.data.length > 0 && !of.hasNextPage;
  return (
    <div className="mt-5 flex justify-center">
      {of.hasNextPage && (
        <Button onClick={() => void of.fetchNextPage()} loading={of.isFetchingNextPage}>
          Load more
        </Button>
      )}
      {complete && <p className="text-sm text-ink-muted">That is everything.</p>}
    </div>
  );
}
