import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { ChangePassword, SessionId } from "@/api/types";

/** The browsers signed in to the account, the most recently used first. */
export function useDevices() {
  return useQuery({
    queryKey: keys.devices,
    queryFn: ({ signal }) => request("GET /api/me/sessions", {}, signal),
  });
}

/** Changes the password. The server signs the other devices out with it, so the list is reloaded. */
export function useChangePassword() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (passwords: ChangePassword) => request("PUT /api/me/password", { body: passwords }),
    onSuccess: () => client.invalidateQueries({ queryKey: keys.devices }),
  });
}

/**
 * Signs one device out, or every device but this one when given `"others"`. A device leaves the
 * list when the server says it is signed out, not before: someone may be relying on it.
 */
export function useSignOut() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (device: SessionId | "others") =>
      device === "others"
        ? request("DELETE /api/me/sessions", {})
        : request("DELETE /api/me/sessions/{session_id}", { path: { session_id: device } }),
    // After a failure too: a device that was gone already is why it failed.
    onSettled: () => client.invalidateQueries({ queryKey: keys.devices }),
  });
}
