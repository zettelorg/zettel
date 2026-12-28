import { queryOptions, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";

import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { ApiErrorCode, ConnectionKind, PendingConnection, ProviderName } from "@/api/types";
import { leaveFor } from "@/lib/leave";
import { showToast } from "@/ui";

/**
 * The connection that waits for a yes, found by a cookie the provider's answer left. Asked once
 * for each visit: what is shown is the question a yes then names.
 */
const pendingConnectionQuery = queryOptions({
  queryKey: keys.pendingConnection,
  queryFn: ({ signal }) => request("GET /api/auth/connect", {}, signal),
  staleTime: Infinity,
  gcTime: 0,
  meta: { handles: "all" },
});

/** Why a yes connected nothing, although its question was still the open one. */
export type Refusal = "taken" | "signed_out";

/**
 * What the server ends a yes with, by its code. `closed`: the question it named is not the open
 * one any more, because it waited too long or another tab was asked a newer one since.
 */
const endings = {
  not_found: "closed",
  conflict: "taken",
  unauthenticated: "signed_out",
} as const satisfies Partial<Record<ApiErrorCode, Refusal | "closed">>;

const ended = [
  "not_found",
  "conflict",
  "unauthenticated",
] as const satisfies readonly (keyof typeof endings)[];

function endingOf(error: unknown): Refusal | "closed" | null {
  const code = errorCode(error);
  const known = ended.find((one) => one === code);
  return known === undefined ? null : endings[known];
}

/**
 * Where the page stands. `waiting` is the question. `late`: somebody arrived and nothing waits,
 * because it is kept for ten minutes. `closed`: a yes named a question that is no longer the open
 * one. `refused`: the server took the yes and connected nothing.
 */
export type Connection =
  | { state: "loading" }
  | { state: "waiting"; pending: PendingConnection }
  | { state: "late" }
  | { state: "closed" }
  | { state: "refused"; why: Refusal; provider: ProviderName }
  | { state: "unknown"; error: unknown };

/**
 * Where somebody goes on without a connection: to the page they started from. `sign_in`: they came
 * with a password, and this address of the sign-in page has a form for it on every server.
 */
const origins = {
  link: { to: "/account/security" },
  sign_in: { to: "/login", search: { password: true } },
} as const satisfies Record<ConnectionKind, { to: string; search?: { password: true } }>;

/** The question of `/connect`, and what a yes and a no do. */
export function useConnection() {
  const client = useQueryClient();
  const navigate = useNavigate();
  const pending = useQuery(pendingConnectionQuery);

  const confirm = useMutation({
    // Names the question on screen: another tab may have been asked a newer one since, and a yes
    // here must not count for it.
    mutationFn: ({ id }: PendingConnection) => request("POST /api/auth/connect", { body: { id } }),
    onSuccess: async (_answer, { kind, provider }) => {
      // `sign_in`: signed in by this, as somebody the page knows nothing about yet. The app
      // starts anew, which also erases what another person may have left in this browser.
      switch (kind) {
        case "sign_in":
          leaveFor("/");
          return;
        case "link":
          await client.invalidateQueries({ queryKey: keys.accountSignIn });
          showToast({ title: `${provider} is connected`, tone: "success" });
          await navigate({ ...origins.link, replace: true });
      }
    },
    meta: { handles: ended },
  });

  const cancel = useMutation({
    mutationFn: (_kind: ConnectionKind) => request("DELETE /api/auth/connect", {}),
    onSuccess: (_answer, kind) => navigate({ ...origins[kind], replace: true }),
  });

  return {
    connection: standing(pending, confirm.error),
    /** A yes or a no is on its way, or has been given: neither button takes another press. */
    answering: confirm.isPending || confirm.isSuccess || cancel.isPending || cancel.isSuccess,
    confirming: confirm.isPending || confirm.isSuccess,
    confirm: confirm.mutate,
    cancel: cancel.mutate,
    asking: pending.isRefetching,
    askAgain: () => void pending.refetch(),
  };
}

type Asked = Pick<ReturnType<typeof useQuery<PendingConnection>>, "data" | "error" | "isPending">;

function standing({ data, error, isPending }: Asked, refusal: unknown): Connection {
  if (isPending) return { state: "loading" };
  if (data === undefined) {
    return errorCode(error) === "not_found" ? { state: "late" } : { state: "unknown", error };
  }
  const why = endingOf(refusal);
  if (why === null) return { state: "waiting", pending: data };
  return why === "closed"
    ? { state: "closed" }
    : { state: "refused", why, provider: data.provider };
}
