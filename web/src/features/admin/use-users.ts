import { queryOptions, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { AdminUser, UserChange, UserId } from "@/api/types";
import { useMe } from "@/app/session";
import { refusals, settle, useAttempts, type Secret } from "@/features/settings";

/** Every account on the server. */
export const usersQuery = queryOptions({
  queryKey: keys.adminUsers,
  queryFn: ({ signal }) => request("GET /api/admin/users", {}, signal),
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
  user_id: UserId;
  change: UserChange;
}

/**
 * Disables or enables an account, or gives or takes the server admin role. The list shows it
 * once the server has answered. `attempts` says, account by account, whose change is on its way
 * and whose was refused.
 */
export function useChangeUser() {
  const me = useMe();
  const client = useQueryClient();
  const router = useRouter();
  const { attempts, began, succeeded, failed } = useAttempts<UserId>();
  const mutation = useMutation({
    mutationFn: ({ user_id, change }: AccountChange) =>
      request("PATCH /api/admin/users/{user_id}", { path: { user_id }, body: { change } }),
    onMutate: ({ user_id }) => began(user_id),
    onSuccess: (changed, { user_id }) => {
      // The answer is the account as it is now, so the list shows it without waiting again.
      client.setQueryData<AdminUser[]>(keys.adminUsers, (users) =>
        users?.map((user) => (user.id === user_id ? changed : user)),
      );
      succeeded(user_id);
    },
    onError: (error, { user_id }) => failed(user_id, error),
    onSettled: async (changed, error, { user_id }) => {
      if (changed !== undefined && user_id === me.user_id) {
        // These pages may be closed to them now, and asking for the list again would only be
        // refused. The router decides, with the new session.
        await client.invalidateQueries({ queryKey: keys.session, refetchType: "none" });
        await router.invalidate();
        return;
      }
      await settle(client, error, keys.adminUsers);
    },
    meta: { handles: changeRefusals.handles },
  });
  return { ...mutation, attempts };
}

export const resetRefusals = refusals([
  "conflict",
  "This account is disabled, so nobody could use the link. Enable the account first.",
]);

/** Makes a link that sets a new password. It goes to `show`; the mutation keeps nothing of it. */
export function useResetLink(show: (secret: Secret) => void) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (user_id: UserId) => {
      const link = await request("POST /api/admin/users/{user_id}/reset-link", {
        path: { user_id },
      });
      show({ kind: "reset_link", value: link.url, expiresAt: link.expires_at });
    },
    // Refused: the account was disabled in the meantime, and the list should say so.
    onError: (error) => settle(client, error, keys.adminUsers),
    meta: { handles: resetRefusals.handles },
  });
}
