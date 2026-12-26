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

/** Why a yes connected nothing, other than that the question had run out. */
export type Refusal = "taken" | "signed_out";

/** What the server ends the question with, by its code. The page says each in its own words. */
const endings = {
  not_found: "late",
  conflict: "taken",
  unauthenticated: "signed_out",
} as const satisfies Partial<Record<ApiErrorCode, Refusal | "late">>;

const ended = [
  "not_found",
  "conflict",
  "unauthenticated",
] as const satisfies readonly (keyof typeof endings)[];

function endingOf(error: unknown): Refusal | "late" | null {
  const code = errorCode(error);
  const known = ended.find((one) => one === code);
  return known === undefined ? null : endings[known];
}

/**
 * Where the page stands. `waiting` is the question. `late`: it is kept for ten minutes, and they
 * are over. `refused`: the server took the yes and connected nothing.
 */
export type Connection =
  | { state: "loading" }
  | { state: "waiting"; pending: PendingConnection }
  | { state: "late" }
  | { state: "refused"; why: Refusal; provider: ProviderName }
  | { state: "unknown"; error: unknown };

/** Where somebody goes on without a connection: to the page they started from. */
const origins = {
  link: "/account/security",
  sign_in: "/login",
} as const satisfies Record<ConnectionKind, string>;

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
          await navigate({ to: origins.link, replace: true });
      }
    },
    meta: { handles: ended },
  });

  const cancel = useMutation({
    mutationFn: (_kind: ConnectionKind) => request("DELETE /api/auth/connect", {}),
    onSuccess: (_answer, kind) => navigate({ to: origins[kind], replace: true }),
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
    return endingOf(error) === "late" ? { state: "late" } : { state: "unknown", error };
  }
  const why = endingOf(refusal);
  if (why === null) return { state: "waiting", pending: data };
  return why === "late" ? { state: "late" } : { state: "refused", why, provider: data.provider };
}
