import { useState } from "react";

/** How the latest change to one row went, while that is worth showing. */
export type Attempt = { status: "pending" } | { status: "failed"; error: unknown };

/**
 * The changes to the rows of a list, row by row. `useMutation` remembers only the request made
 * last, so a second change would take the first one's "busy" and its failure off the screen. Call
 * `began`, `succeeded` and `failed` from the mutation's `onMutate`, `onSuccess` and `onError`.
 */
export function useAttempts<Row extends string>() {
  const [attempts, setAttempts] = useState<ReadonlyMap<Row, Attempt>>(new Map());
  const note = (row: Row, attempt: Attempt | null) => {
    setAttempts((now) => {
      const next = new Map(now);
      if (attempt === null) next.delete(row);
      else next.set(row, attempt);
      return next;
    });
  };
  return {
    attempts,
    began: (row: Row) => note(row, { status: "pending" }),
    succeeded: (row: Row) => note(row, null),
    failed: (row: Row, error: unknown) => note(row, { status: "failed", error }),
  };
}

export type Attempts<Row extends string> = ReturnType<typeof useAttempts<Row>>["attempts"];

/** The rows whose latest change failed, each with why. */
export function failures<Row extends string>(attempts: Attempts<Row>): [Row, unknown][] {
  return [...attempts].flatMap(([row, attempt]) =>
    attempt.status === "failed" ? [[row, attempt.error] satisfies [Row, unknown]] : [],
  );
}
