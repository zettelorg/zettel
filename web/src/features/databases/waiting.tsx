import { errorMessage } from "@/api/errors";
import { Button, Callout, Skeleton } from "@/ui";

import { useShown } from "./context";

/** In the place of rows that nobody has read yet. */
export function Waiting() {
  return (
    <div role="status" aria-label="Loading the rows" aria-busy="true" className="grid gap-3 py-3">
      <Skeleton className="w-11/12" />
      <Skeleton className="w-4/5" />
      <Skeleton className="w-3/5" />
    </div>
  );
}

/** What there is to say about the rows as a whole: that they could not be read, or may be old. */
export function RowsState() {
  const { rows, sheet } = useShown();
  const { state } = rows;
  const again = (
    <Button size="sm" onClick={() => sheet.rows.reload()}>
      Try again
    </Button>
  );
  if (state.is === "failed") {
    return (
      <Callout tone="danger" className="my-2" action={again}>
        The rows could not be loaded. {errorMessage(state.error)}
      </Callout>
    );
  }
  if (state.is === "ready" && state.behind) {
    return (
      <Callout tone="warn" className="my-2" action={again}>
        The server did not answer. These rows may be older than what is there now.
      </Callout>
    );
  }
  return null;
}
