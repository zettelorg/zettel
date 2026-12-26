import { queryOptions } from "@tanstack/react-query";

import { keys } from "./keys";
import { request } from "./request";
import type { InviteToken } from "./types";

/**
 * What an invite is for, and who the server takes the person at this browser for. `serial` stands
 * for the token in the key, where a secret must not be. `person` is who is signed in, as far as
 * the asker knows: the invite offers something else to somebody else, so it is asked again for
 * them.
 *
 * It is defined here, below the features, because the first code of a page asks for it as soon as
 * it has taken the token from the address, next to the question of who is signed in. The answer
 * keeps for a moment, until the page that shows it is there.
 */
export function invitePreviewQuery(token: InviteToken, serial: number, person: string | null) {
  return queryOptions({
    queryKey: [...keys.invitePreview, serial, person],
    queryFn: ({ signal }) => request("POST /api/auth/invites/preview", { body: { token } }, signal),
    staleTime: 10_000,
    gcTime: 10_000,
    // The page says whatever happens, in place of the invite.
    meta: { handles: "all" },
  });
}
