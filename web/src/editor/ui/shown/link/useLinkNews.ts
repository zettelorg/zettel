import { useSyncExternalStore } from "react";

import type { Followed, LinkShows } from "./links";
import type { LinkNews } from "./states";

export const useFollowed = <Value>({ subscribe, get }: Followed<Value>): Value =>
  useSyncExternalStore(subscribe, get);

/** Everything that is known of the links of the page. Whoever follows it has the server asked. */
export function useLinkNews(links: LinkShows): LinkNews {
  const offers = useFollowed(links.offers);
  const previews = useFollowed(links.previews);
  const tries = useFollowed(links.tries);
  return { offers, previews, tries };
}
