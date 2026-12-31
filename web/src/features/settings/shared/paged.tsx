import { Button } from "@/ui";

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
