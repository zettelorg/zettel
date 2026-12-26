import { useMutation, useQueryClient, type QueryKey } from "@tanstack/react-query";

import type { ApiErrorCode, SetGrant } from "@/api/types";
import { settle, useAttempts } from "@/features/settings";

import { granteeKey } from "./grantees";

export interface GrantSending {
  /** Sends one change to the server. */
  send: (grant: SetGrant) => Promise<unknown>;
  /** What to ask the server for again afterwards, whatever came of the change. */
  lists: readonly QueryKey[];
  /** The refusals the list explains itself, so that no toast says them a second time. */
  handles: readonly ApiErrorCode[];
}

/**
 * The changes to a list of who has access, line by line. Nothing is shown as changed before the
 * server has answered and the list was loaded again: until then the line is busy, and after a
 * refusal it is as it was, with the reason under it. Several changes run at the same time.
 */
export function useGrants({ send, lists, handles }: GrantSending) {
  const client = useQueryClient();
  const rows = useAttempts<string>();
  const { mutate } = useMutation({
    mutationFn: send,
    onMutate: ({ grantee }) => rows.began(granteeKey(grantee)),
    // The line stays busy until the list is back, so it never shows the old state as the new one.
    onSuccess: async (_nothing, { grantee }) => {
      await settle(client, null, ...lists);
      rows.succeeded(granteeKey(grantee));
    },
    onError: async (error, { grantee }) => {
      await settle(client, error, ...lists);
      rows.failed(granteeKey(grantee), error);
    },
    meta: { handles },
  });
  return { attempts: rows.attempts, change: mutate };
}

export type Grants = ReturnType<typeof useGrants>;
