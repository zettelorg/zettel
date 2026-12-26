import { dehydrate, hashKey, type QueryClient } from "@tanstack/react-query";
import type { PersistedClient } from "@tanstack/react-query-persist-client";

import { keys } from "@/api/keys";
import type { WorkspaceSummary } from "@/api/types";
import { BUILD } from "@/lib/build";

export const sessionHash = hashKey(keys.session);

/** What of a workspace is in its small copy, besides the session. */
export const smallKeys = ({ id }: WorkspaceSummary) => [
  keys.spaces(id),
  keys.recent(id),
  keys.favorites(id),
];

/**
 * The session and the small lists of `workspace`, as they were last answered, dated `timestamp`.
 * A list that could not be asked for again keeps what it had: a failed question is no reason to
 * forget the answer before it.
 */
export function smallCopy(
  client: QueryClient,
  workspace: WorkspaceSummary,
  timestamp: number,
): PersistedClient {
  const wanted = new Set([sessionHash, ...smallKeys(workspace).map((key) => hashKey(key))]);
  const state = dehydrate(client, {
    shouldDehydrateQuery: (query) => query.state.data !== undefined && wanted.has(query.queryHash),
    shouldDehydrateMutation: () => false,
  });
  const queries = state.queries.map((query) => ({
    ...query,
    state: {
      ...query.state,
      status: "success" as const,
      fetchStatus: "idle" as const,
      error: null,
      fetchFailureCount: 0,
      fetchFailureReason: null,
      isInvalidated: false,
    },
  }));
  return { buster: BUILD, timestamp, clientState: { ...state, queries } };
}

/** Whether an answer says that the account it is about is disabled, as a password reset's does. */
export function saysDisabled(answer: unknown): boolean {
  return (
    typeof answer === "object" &&
    answer !== null &&
    "account" in answer &&
    answer.account === "disabled"
  );
}
