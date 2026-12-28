import { queryOptions, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { ApiErrorCode, ProviderKey, ProviderName } from "@/api/types";

/** The ways into the person's own account: whether a password is set, and each provider's link. */
const accountSignInQuery = queryOptions({
  queryKey: keys.accountSignIn,
  queryFn: ({ signal }) => request("GET /api/me/sign-in", {}, signal),
});

export function useAccountSignIn() {
  return useQuery(accountSignInQuery);
}

/**
 * What to do after `reauthenticate`. The app opens the sign-in dialog by itself, and nothing is
 * sent a second time: after signing in, the person repeats what they asked for.
 */
export function proofFirst(action: "Connect" | "Disconnect"): string {
  return `Sign in again first: this needs proof that it is you. Then choose ${action} once more.`;
}

/** Why the server keeps a connection, in the question that asked to end it. */
const refusals = {
  conflict: (name) =>
    `Nothing was disconnected. Right now ${name} is the only way into this account, so it stays connected. Set a password first.`,
  last_owner: (name) =>
    `Nothing was disconnected. ${name} let you into a workspace that has no other owner, and you would leave it. Make somebody else an owner there first.`,
  not_found: (name) =>
    `There was nothing to disconnect: ${name} is no longer connected to this account.`,
  reauthenticate: () => proofFirst("Disconnect"),
} as const satisfies Partial<Record<ApiErrorCode, (name: ProviderName) => string>>;

const refused = [
  "conflict",
  "last_owner",
  "not_found",
  "reauthenticate",
] as const satisfies readonly (keyof typeof refusals)[];

/** One sentence about a disconnect that failed, for the question that is still open. */
export function disconnectFailure(error: unknown, name: ProviderName): string {
  const code = errorCode(error);
  const known = refused.find((one) => one === code);
  return known === undefined ? "That did not work. Try again, or cancel." : refusals[known](name);
}

/**
 * Ends the connection to a provider. The server also ends the other sessions that began there, so
 * the device list is asked for again with the sign-in methods. Both also after a refusal: the page
 * offered something the server no longer allows, so what it shows is out of date. The workspaces that
 * the provider gave are gone as well, so who is signed in is asked for again too.
 */
export function useDisconnect() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (provider: ProviderKey) =>
      request("DELETE /api/me/sign-in/{provider}", { path: { provider } }),
    onSettled: () =>
      Promise.all([
        client.invalidateQueries({ queryKey: keys.accountSignIn }),
        client.invalidateQueries({ queryKey: keys.session }),
        client.invalidateQueries({ queryKey: keys.devices }),
      ]),
    // Said in the question. `reauthenticate` is left to the app, which opens the sign-in dialog.
    meta: { handles: ["conflict", "last_owner", "not_found"] },
  });
}
