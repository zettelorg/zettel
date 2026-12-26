import { MutationCache, QueryCache, QueryClient, type Query } from "@tanstack/react-query";

import { behaviourOf, errorCode, errorMessage, type errorBehaviour } from "@/api/errors";
import { queryRetryDelay, shouldRetryQuery } from "@/api/query-retry";
import { dismissToast, showToast } from "@/ui";

import { signInPrompt } from "./sign-in-prompt";

interface ErrorMeta extends Record<string, unknown> {
  /**
   * What this query or mutation shows by itself, so that no toast or dialog comes on top:
   *
   * - codes, as in `handles: ["conflict"]`;
   * - `"form"`: every failure, where the person is looking. Only a session that has ended is
   *   still the sign-in dialog's;
   * - `"all"`, when a screen of its own shows whatever happens.
   */
  handles?: readonly Code[] | "form" | "all";
}

type Code = keyof typeof errorBehaviour;

/** Whether whoever made the request shows this failure, so that nothing here may. */
function isHandled(error: unknown, handles: ErrorMeta["handles"] = []): boolean {
  if (handles === "all") return true;
  if (handles === "form") return behaviourOf(error) !== "sign_in";
  const code = errorCode(error);
  return code !== null && handles.includes(code);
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
  if (isHandled(error, meta?.handles)) return;
  const behaviour = behaviourOf(error);
  // The session is over, or the action wants the person to prove now who they are.
  if (behaviour === "sign_in") {
    signInPrompt.open(errorCode(error) === "reauthenticate" ? "fresh" : "any");
  }
  // Whatever a mutation was about to change is gone. The page itself is still there, so there is
  // no screen that could say so.
  const unseen = behaviour === "page" && kind === "mutation";
  if (behaviour === "toast" || unseen) toastOnce(errorMessage(error));
}

/**
 * A screen owns its first failure: with no data yet it shows the error in place of its content, by
 * suspending (`useSuspenseQuery`, then the error screen) or from `query.error`. Only when a refetch
 * fails, below data that is still on the screen, is there a toast. The sign-in dialog opens anyway.
 */
function reportQuery(
  error: unknown,
  { state, meta }: Pick<Query<unknown, unknown>, "state" | "meta">,
): void {
  const isFirst = state.data === undefined && behaviourOf(error) !== "sign_in";
  if (!isFirst) report(error, "query", meta);
}

/** The one cache of the app. `eraseLocalData` empties it when someone signs out. */
export const queryClient = new QueryClient({
  queryCache: new QueryCache({
    onError: reportQuery,
  }),
  mutationCache: new MutationCache({
    onError: (error, _input, _result, mutation) => report(error, "mutation", mutation.meta),
  }),
  defaultOptions: {
    // "always": without it a request made offline waits unseen and is sent later, when the person
    // has long moved on. This way it fails at once and says so. Reads are repeated when the network
    // is back, which "always" would switch off.
    queries: {
      retry: shouldRetryQuery,
      retryDelay: queryRetryDelay,
      refetchOnWindowFocus: false,
      refetchOnReconnect: true,
      networkMode: "always",
    },
    mutations: { networkMode: "always" },
  },
});
