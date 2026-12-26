import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { ChangePassword, SessionInfo } from "@/api/types";
import { settle, useChange } from "@/features/settings";

import { describeDevice } from "./devices";

/** The browsers signed in to the account, the most recently used first. */
export function useDevices() {
  return useQuery({
    queryKey: keys.devices,
    queryFn: ({ signal }) => request("GET /api/me/sessions", {}, signal),
  });
}

/**
 * How the person can sign in: with a password or without one, and through which providers. The
 * panel for the sign-in methods reads the same answer.
 */
export function useSignInWays() {
  return useQuery({
    queryKey: keys.accountSignIn,
    queryFn: ({ signal }) => request("GET /api/me/sign-in", {}, signal),
  });
}

/** Changes the password. The server signs the other devices out with it, so the list is reloaded. */
export function useChangePassword() {
  const client = useQueryClient();
  return useChange({
    send: (passwords: ChangePassword) => request("PUT /api/me/password", { body: passwords }),
    notDone: () => "Your password was not changed.",
    done: () => client.invalidateQueries({ queryKey: keys.devices }),
  });
}

/** One device, or every device but this one. */
export type SignOut = SessionInfo | "others";

/** The row a sign-out shows in: the device's own, or one for all the others together. */
export function signOutRow(device: SignOut): string {
  return device === "others" ? "others" : device.id;
}

/**
 * Signs one device out, or every device but this one. A device leaves the list when the server
 * says it is signed out, not before: someone may be relying on it.
 */
export function useSignOut() {
  const client = useQueryClient();
  return useChange({
    send: (device: SignOut) =>
      device === "others"
        ? request("DELETE /api/me/sessions", {})
        : request("DELETE /api/me/sessions/{session_id}", { path: { session_id: device.id } }),
    row: signOutRow,
    notDone: (device) =>
      device === "others"
        ? "The other devices were not signed out."
        : `${describeDevice(device.user_agent)} was not signed out.`,
    // "No such session" is what was wanted. The list, asked again, shows it.
    wanted: ["not_found"],
    // After a failure too: a device that was gone already is why it failed.
    settled: (_nothing, error) => settle(client, error, keys.devices),
  });
}
