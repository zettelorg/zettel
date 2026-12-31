import { queryOptions, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";

import { keys } from "@/api/keys";
import { itemsOf } from "@/api/list";
import { request } from "@/api/request";
import type { AdminUser, UserChange } from "@/api/types";
import { useMe } from "@/app/session";
import { refusals, settle, useChange, type Secret } from "@/features/settings";

/** Every account on the server. */
export const usersQuery = queryOptions({
  queryKey: keys.adminUsers,
  queryFn: ({ signal }) => itemsOf(request("GET /api/admin/users", {}, signal)),
});

export function useUsers() {
  return useQuery(usersQuery);
}

export const changeRefusals = refusals(
  [
    "last_admin",
    "This server needs at least one admin who can sign in. Make someone else an admin first.",
  ],
  ["conflict", "This cannot be done to the account you are signed in with. Ask another admin."],
);

export interface AccountChange {
  /** The account as it was listed when the change was asked for. */
  user: AdminUser;
  change: UserChange;
}

/**
 * Disables or enables an account, or gives or takes the server admin role. The list shows it
 * once the server has answered, and says account by account whose change is on its way. Each of
 * them is asked about first, so a refusal is said by the dialog that asked.
 */
export function useChangeUser() {
  const me = useMe();
  const client = useQueryClient();
  const router = useRouter();
  return useChange({
    send: ({ user, change }: AccountChange) =>
      request("PATCH /api/admin/users/{user_id}", { path: { user_id: user.id }, body: { change } }),
    row: ({ user }) => user.id,
    notDone: ({ user }) => `The account of ${user.display_name} was not changed.`,
    unknown: ({ user }) => `We don't know if the account of ${user.display_name} was changed.`,
    known: () => changeRefusals,
    done: (changed, { user }) => {
      // The answer is the account as it is now, so the list shows it without waiting again.
      client.setQueryData<AdminUser[]>(keys.adminUsers, (users) =>
        users?.map((one) => (one.id === user.id ? changed : one)),
      );
    },
    settled: async (changed, error, { user }) => {
      if (changed !== undefined && user.id === me.user_id) {
        // These pages may be closed to them now, and asking for the list again would only be
        // refused. The router decides, with the new session.
        await client.invalidateQueries({ queryKey: keys.session, refetchType: "none" });
        await router.invalidate();
        return;
      }
      await settle(client, error, keys.adminUsers);
    },
  });
}

/** Makes a link that sets a new password. It goes to `show`; the mutation keeps nothing of it. */
export function useResetLink(show: (secret: Secret) => void) {
  const client = useQueryClient();
  return useChange({
    send: async (user: AdminUser) => {
      const link = await request("POST /api/admin/users/{user_id}/reset-link", {
        path: { user_id: user.id },
      });
      show({ kind: "reset_link", value: link.url, expiresAt: link.expires_at });
    },
    notDone: () => "No reset link was made.",
    settled: (_nothing, error) =>
      settle(client, error, ...(error === null ? [] : [keys.adminUsers])),
  });
}
