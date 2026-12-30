import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { DecideScimHeld, OldScimSecret } from "@/api/types";
import { refusals, settle, useChange, type Secret } from "@/features/settings";

/** Whether the provider may tell this server about people by itself, and what is on its list. */
export function useScim() {
  return useQuery({
    queryKey: keys.adminScim,
    queryFn: ({ signal }) => request("GET /api/admin/sso/scim", {}, signal),
    // The page says in its own place that it could not be loaded.
    meta: { handles: "all" },
  });
}

/**
 * Makes the secret for the provider. It goes to `show`; the mutation keeps nothing of it. If the
 * answer gets lost, the next attempt makes another: the server then drops the one that nobody has
 * seen, and not the one that the provider uses.
 */
export function useNewScimSecret(show: (secret: Secret) => void) {
  const client = useQueryClient();
  return useChange({
    send: async (before: OldScimSecret) => {
      const made = await request("POST /api/admin/sso/scim/secret", { body: { before } });
      show({ kind: "provider_secret", value: made.secret, expiresAt: null });
    },
    notDone: () => "No secret was made.",
    unknown: () => "We don’t know if a secret was made.",
    look: "If one was, nobody has seen it: make another.",
    settled: (_nothing, error) => settle(client, error, keys.adminScim),
  });
}

export function useTurnScimOff() {
  const client = useQueryClient();
  return useChange({
    send: (_: null) => request("DELETE /api/admin/sso/scim", {}),
    notDone: () => "It was not turned off.",
    unknown: () => "We don’t know if it was turned off.",
    settled: (_nothing, error) => settle(client, error, keys.adminScim),
  });
}

const others = refusals([
  "conflict",
  "It would do something else by now than what was shown, so nothing was changed. Close this and look at them again.",
]);

/** Says whether the list is right about the people from whom it would take something. */
export function useDecideHeld() {
  const client = useQueryClient();
  return useChange({
    send: (decision: DecideScimHeld) =>
      request("POST /api/admin/sso/scim/held", { body: decision }),
    notDone: () => "Nothing was changed.",
    unknown: () => "We don’t know if that was done.",
    known: () => others,
    settled: (_nothing, error) => settle(client, error, keys.adminScim, keys.adminUsers),
  });
}
