import { useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { SessionState } from "@/api/types";
import { settle, useChange } from "@/features/settings";

/**
 * Saves the person's name. The answer is the whole account, so it replaces what the session
 * holds, and every screen that shows the name follows without asking again.
 */
export function useRenameMe() {
  const client = useQueryClient();
  return useChange({
    send: (display_name: string) => request("PATCH /api/me", { body: { display_name } }),
    notDone: () => "Your name was not saved.",
    unknown: () => "We don't know if your name was saved.",
    // Without an answer nobody knows which name the account has: the session says it.
    settled: (_me, error) => settle(client, error, ...(error === null ? [] : [keys.session])),
    done: (me) => {
      const session: SessionState = { state: "authenticated", me };
      client.setQueryData(keys.session, session);
    },
  });
}
