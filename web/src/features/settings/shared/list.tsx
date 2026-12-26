import { useQueryClient } from "@tanstack/react-query";

import { behaviourOf, errorCode, errorMessage } from "@/api/errors";
import { keys } from "@/api/keys";
import { Button, EmptyState, FormError, type EmptyStateProps } from "@/ui";

import { DataTable, TableSkeleton, type TableShape } from "./data-table";

export interface LoadFailureProps {
  /** What could not be loaded: "the members". */
  what: string;
  error: Error;
  onRetry: () => void;
  retrying: boolean;
}

/**
 * In place of content that could not be loaded the first time, with the way to try again. What
 * the person may not see at all, or what is gone, becomes the "not found" screen instead.
 */
export function LoadFailure({ what, error, onRetry, retrying }: LoadFailureProps) {
  const client = useQueryClient();
  if (behaviourOf(error) === "page") throw error;
  const tryAgain = () => {
    // Refused: the person's role may have changed since the session was loaded. Asking who they
    // are now lets the page say who may open it, instead of failing again.
    if (errorCode(error) === "forbidden") void client.invalidateQueries({ queryKey: keys.session });
    onRetry();
  };
  return (
    <div className="flex flex-col items-start gap-3">
      <FormError>
        Could not load {what}. {errorMessage(error)}
      </FormError>
      <Button onClick={tryAgain} loading={retrying}>
        Try again
      </Button>
    </div>
  );
}

/**
 * What a list needs to know of the request behind it. The result of `useQuery` is one, and so is
 * that of `useInfiniteQuery` once its pages are joined with `select`.
 */
export interface ListState<Row> {
  /** The rows, once they were loaded. They stay when a later request fails. */
  data: readonly Row[] | undefined;
  error: Error | null;
  refetch: () => unknown;
  isRefetching: boolean;
}

export interface ListSectionProps<Row> extends TableShape<Row> {
  query: ListState<Row>;
  rowKey: (row: Row) => string;
  /** What the rows are, for the sentence when they cannot be loaded: "the members". */
  what: string;
  /** What to show for a list without rows: what will be here, and how to make the first one. */
  empty: EmptyStateProps;
}

/**
 * A list from the server in each of its states: on its way, failed, empty, or a table of rows.
 * The pages that list things differ in their columns and actions, and share this.
 */
export function ListSection<Row>({ query, rowKey, what, empty, ...shape }: ListSectionProps<Row>) {
  // Rows that are on the screen stay when asking again fails: a toast says that, not this.
  if (query.data !== undefined) {
    return query.data.length === 0 ? (
      <div className="rounded-lg bg-sunken">
        <EmptyState {...empty} />
      </div>
    ) : (
      <DataTable {...shape} rows={query.data} rowKey={rowKey} />
    );
  }
  if (query.error === null) return <TableSkeleton {...shape} />;
  return (
    <LoadFailure
      what={what}
      error={query.error}
      onRetry={() => void query.refetch()}
      retrying={query.isRefetching}
    />
  );
}
