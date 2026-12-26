import { Button, Callout } from "@/ui";

/** What a screen needs to know of the request behind a list. The result of `useQuery` is one. */
export interface Asked {
  data: unknown;
  error: Error | null;
  refetch: () => unknown;
  isRefetching: boolean;
}

/**
 * Whether what is shown is older than the last question: there is an answer from before, and the
 * server could not be asked again since. The screen then does not know what is true now.
 */
export function isOutOfDate({ data, error }: Pick<Asked, "data" | "error">): boolean {
  return data !== undefined && error !== null;
}

export interface OutOfDateProps {
  query: Asked;
  /** What could not be asked for again, as the sentence starts: "This list". */
  what: string;
}

/**
 * Says that a list is not known to be current, with the way to ask again. Nothing is drawn while
 * the list is what the server last said. A screen that shows this offers no change: every change
 * would be made on the strength of something that may no longer be so.
 */
export function OutOfDate({ query, what }: OutOfDateProps) {
  if (!isOutOfDate(query)) return null;
  return (
    <Callout
      tone="warn"
      className="mb-4"
      action={
        <Button size="sm" onClick={() => void query.refetch()} loading={query.isRefetching}>
          Reload
        </Button>
      }
    >
      {what} could not be reloaded, so it may be out of date. Nothing can be changed here until it
      is.
    </Callout>
  );
}
