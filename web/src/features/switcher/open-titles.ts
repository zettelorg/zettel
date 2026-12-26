import type { PageId } from "@/api/types";
import { openTitleIndex, type TitleSearch } from "@/lib/title-index";

/** The index of titles of a workspace, in a worker of this browser. */
export function openTitles(): TitleSearch<PageId> {
  return openTitleIndex<PageId>();
}
