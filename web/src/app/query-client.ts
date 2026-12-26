import { MutationCache, QueryCache, QueryClient } from "@tanstack/react-query";

import { behaviourOf, errorCode, errorMessage, type errorBehaviour } from "@/api/errors";
import { shouldRetryQuery } from "@/api/query-retry";
import { dismissToast, showToast } from "@/ui";

import { signInPrompt } from "./sign-in-prompt";

interface ErrorMeta extends Record<string, unknown> {
  /**
   * Codes this query or mutation shows by itself, so that no toast or dialog comes on top:
   * `meta: { handles: ["conflict"] }`, or `"all"` when a screen of its own shows whatever happens.
   */
  handles?: readonly (keyof typeof errorBehaviour)[] | "all";
}

declare module "@tanstack/react-query" {
  interface Register {
    queryMeta: ErrorMeta;
    mutationMeta: ErrorMeta;
  }
}

let lastToast: { title: string; id: string } | null = null;

/** A server that is down fails every request of a page at once. One toast says it. */
function toastOnce(title: string): void {
  if (lastToast?.title === title) dismissToast(lastToast.id);
  lastToast = { title, id: showToast({ title, tone: "danger" }) };
}

/**
 * Where every failed query and mutation ends up. `errorBehaviour` decides: the dialog and the
 * toasts are shown from here, and the rest is left to the caller.
 */
function report(error: unknown, kind: "query" | "mutation", meta: ErrorMeta | undefined): void {
  const code = errorCode(error);
  const handles = meta?.handles ?? [];
  if (handles === "all" || (code !== null && handles.includes(code))) return;
  const behaviour = behaviourOf(error);
  if (behaviour === "sign_in") signInPrompt.open();
  // Whatever a mutation was about to change is gone. The page itself is still there, so there is
  // no screen that could say so.
  const unseen = behaviour === "page" && kind === "mutation";
  if (behaviour === "toast" || unseen) toastOnce(errorMessage(error));
}

/** The one cache of the app. `eraseLocalData` empties it when someone signs out. */
export const queryClient = new QueryClient({
  queryCache: new QueryCache({
    onError: (error, query) => report(error, "query", query.meta),
  }),
  mutationCache: new MutationCache({
    onError: (error, _input, _result, mutation) => report(error, "mutation", mutation.meta),
  }),
  defaultOptions: {
    queries: { retry: shouldRetryQuery, refetchOnWindowFocus: false },
  },
});
