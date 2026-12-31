import { useQuery, useQueryClient } from "@tanstack/react-query";

import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { itemsOf } from "@/api/list";
import { request } from "@/api/request";
import type { ChangePassword, SessionInfo } from "@/api/types";
import { completeSignIn, useMe } from "@/app/session";
import { refusals, settle, useChange } from "@/features/settings";

import { describeDevice } from "./devices";

/** The browsers signed in to the account, the most recently used first. */
export function useDevices() {
  return useQuery({
    queryKey: keys.devices,
    queryFn: ({ signal }) => itemsOf(request("GET /api/me/sessions", {}, signal)),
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

export const passwordRefusals = refusals(
  ["invalid_credentials", "That is not your current password. Check it and try again."],
  [
    "already_done",
    "Your password was changed, and this browser was signed out with it. Load this page again and sign in with the new password.",
  ],
);

/**
 * Changes the password. The server signs the other devices out with it, so the list is reloaded.
 *
 * The answer gives this browser's session a new secret. If it got lost on the way, the password is
 * changed and nobody is signed in here any more, so the new password signs the person in again.
 */
export function useChangePassword() {
  const client = useQueryClient();
  const { email } = useMe();
  return useChange({
    send: async (passwords: ChangePassword) => {
      try {
        await request("PUT /api/me/password", { body: passwords });
      } catch (error) {
        if (errorCode(error) !== "already_done") throw error;
        const body = { email, password: passwords.new, kind: "browser" } as const;
        const me = await request("POST /api/auth/login", { body }).catch(() => null);
        if (me === null) throw error;
        await completeSignIn(me);
      }
    },
    notDone: () => "Your password was not changed.",
    unknown: () => "We don't know if your password was changed.",
    // Nothing on the screen shows a password. Trying the old one again would be refused if it
    // was changed, and read as a wrong password.
    look: "The server did not say. Try to sign in with the new one: if that works, it was changed.",
    // If it was, the other devices are signed out, which the list of them shows.
    settled: (_nothing, error) => settle(client, error, ...(error === null ? [] : [keys.devices])),
    known: () => passwordRefusals,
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
    unknown: (device) =>
      device === "others"
        ? "We don't know if the other devices were signed out."
        : `We don't know if ${describeDevice(device.user_agent)} was signed out.`,
    // "No such session" is what was wanted. The list, asked again, shows it.
    wanted: ["not_found"],
    // After a failure too: a device that was gone already is why it failed.
    settled: (_nothing, error) => settle(client, error, keys.devices),
  });
}
