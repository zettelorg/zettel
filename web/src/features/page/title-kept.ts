import type { UnsavedTitle } from "@/features/tree";

import { asTitle, type TitleState } from "./title-state";

/**
 * What of a title is not saved, for the browser to keep: whatever the field holds that the server
 * is not known to have. `null` once there is nothing.
 *
 * Somebody else's title is never among the known ones, although this browser may have heard of it:
 * whoever comes back after a reload has not been shown it, and is asked.
 */
export function unsavedIn({ title, own }: TitleState): UnsavedTitle | null {
  switch (title.status) {
    case "idle":
      return null;
    case "editing":
      // Typed back to where it started, or saved, with nothing typed since.
      if (asTitle(title.draft) === title.base) return null;
      return { title: title.draft, known: [title.base, ...own] };
    case "saving":
      return { title: title.draft, known: [title.base, ...own, title.sent] };
    case "failed":
      return { title: title.draft, known: [title.base, ...own] };
    case "taken":
      return { title: title.draft, known: own };
  }
}
