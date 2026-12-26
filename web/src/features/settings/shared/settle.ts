import type { QueryClient, QueryKey } from "@tanstack/react-query";

import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";

/**
 * For `onSettled` of a change: asks the server again for the lists it touched, whatever came of
 * it. A change that failed has often failed because somebody else changed the same thing, so the
 * list was out of date. A refusal for lack of rights means the viewer's own role has changed, so
 * the session is asked again as well, and the screen then says who may do what.
 *
 * The request counts as settled only when the lists are back, so a dialog that waits for it
 * closes over a list that is right.
 */
export function settle(client: QueryClient, error: unknown, ...lists: readonly QueryKey[]) {
  const again = lists.map((queryKey) => client.invalidateQueries({ queryKey }));
  if (errorCode(error) === "forbidden") {
    again.push(client.invalidateQueries({ queryKey: keys.session }));
  }
  return Promise.all(again);
}
