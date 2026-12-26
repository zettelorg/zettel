import { useQueryClient, type QueryKey } from "@tanstack/react-query";
import { useState } from "react";

import { errorCode } from "@/api/errors";
import type { ApiErrorCode, SetGrant } from "@/api/types";
import { settle, useChange, type Refusals } from "@/features/settings";

import { granteeKey } from "./grantees";

/** One change to a list of who has access, with the name to say it by. */
export interface Granting {
  grant: SetGrant;
  /** Who it is about, as the list shows them: "Ben", "Everyone in Family". */
  name: string;
  /** Whether they were on the list before, or are being added to it. */
  as: "change" | "add";
}

export interface GrantSending {
  /** Sends one change to the server. */
  send: (grant: SetGrant) => Promise<unknown>;
  /** What to ask the server for again afterwards, whatever came of the change. */
  lists: readonly QueryKey[];
  /** The list's own words for the refusals of a change. */
  known: Refusals;
}

function notDone({ name, as }: Granting): string {
  return as === "add" ? `${name} was not added.` : `Access for ${name} was not changed.`;
}

/**
 * The changes to a list of who has access, line by line. Nothing is shown as changed before the
 * server has answered and the list was loaded again: until then the line is on its way, and after
 * a refusal it is as it was, with the reason under it. Several changes run at the same time.
 */
export function useGrants({ send, lists, known }: GrantSending) {
  const client = useQueryClient();
  const [refused, setRefused] = useState<ReadonlyMap<string, ApiErrorCode | null>>(new Map());
  const change = useChange({
    // On its way until the list is back, so that a line never shows the old state as the new one.
    send: async ({ grant }: Granting) => {
      const row = granteeKey(grant.grantee);
      const answered = (code: ApiErrorCode | null) =>
        setRefused((before) => new Map(before).set(row, code));
      try {
        await send(grant);
      } catch (error) {
        answered(errorCode(error));
        await settle(client, error, ...lists);
        throw error;
      }
      answered(null);
      await settle(client, null, ...lists);
    },
    row: ({ grant }) => granteeKey(grant.grantee),
    notDone,
    known: () => known,
  });
  return {
    change: change.mutate,
    pending: change.pending,
    /** What was not done, by the key of the grantee, in whole sentences. */
    failures: new Map(change.failures.map(({ row, message }) => [row, message])),
    /** The server's reason for the last refusal about this grantee, for a way out next to it. */
    refusedAs: (row: string): ApiErrorCode | null => refused.get(row) ?? null,
  };
}

export type Grants = ReturnType<typeof useGrants>;
