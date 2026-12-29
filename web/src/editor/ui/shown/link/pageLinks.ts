import { errorMessage } from "@/api/errors";

import { createStore } from "../../store";
import type { LinkShows, LinkSource, Try } from "./links";

/**
 * The links of a page for the blocks that show one: what the server knows, and beside it the tries
 * of whoever has the page open here. A link that is being asked about is not asked about twice.
 */
export function pageLinks({ find, ...known }: LinkSource): LinkShows {
  const tries = createStore<ReadonlyMap<string, Try>>(new Map());
  const tried = (href: string, outcome: Try | null) => {
    const next = new Map(tries.get());
    if (outcome === null) next.delete(href);
    else next.set(href, outcome);
    tries.set(next);
  };
  const stored = (href: string) => {
    const now = known.previews.get();
    return now.is === "here" ? (now.value.get(href) ?? null) : null;
  };
  return {
    ...known,
    tries,
    ask: (href) => {
      if (tries.get().get(href)?.is === "asking") return;
      tried(href, { is: "asking" });
      find(href).then(
        () => tried(href, null),
        (error: unknown) =>
          tried(href, { is: "refused", words: errorMessage(error), over: stored(href) }),
      );
    },
  };
}
