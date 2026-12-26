import { useMutation, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { SessionState } from "@/api/types";
import { shownHere } from "@/features/settings";

/**
 * Saves the person's name. The answer is the whole account, so it replaces what the session
 * holds, and every screen that shows the name follows without asking again.
 */
export function useRenameMe() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (display_name: string) => request("PATCH /api/me", { body: { display_name } }),
    onSuccess: (me) => {
      const session: SessionState = { state: "authenticated", me };
      client.setQueryData(keys.session, session);
    },
    meta: shownHere,
  });
}
