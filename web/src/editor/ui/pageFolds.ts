import type { PageId } from "@/api/types";
import { readStored, writeStored } from "@/lib/storage";

import type { KeptFolds } from "../flat/outlinePlugin";

const NAME = "folds";
/** Of how many pages the folded headings are kept. The ones that were folded last stay. */
const MOST_PAGES = 200;

type Pages = [page: string, ids: string[]][];

const isText = (value: unknown): value is string => typeof value === "string";

/** What is kept, whatever is stored there: another version, or a person, can have written anything. */
function stored(): Pages {
  let pages: unknown;
  try {
    pages = JSON.parse(readStored(NAME) ?? "[]");
  } catch {
    return [];
  }
  if (!Array.isArray(pages)) return [];
  return pages.flatMap((entry: unknown): Pages => {
    if (!Array.isArray(entry)) return [];
    const [page, ids]: unknown[] = entry;
    return isText(page) && Array.isArray(ids) ? [[page, ids.filter(isText)]] : [];
  });
}

/**
 * Which headings of a page this person has folded. That is theirs and not the page's, so it is in this browser, is
 * told to nobody, and goes when they sign out.
 */
export const pageFolds = (page: PageId): KeptFolds => ({
  read: () => stored().find(([one]) => one === page)?.[1] ?? [],
  write: (ids) => {
    const others = stored().filter(([one]) => one !== page);
    const now: Pages = ids.length === 0 ? others : [[page, [...ids]], ...others];
    writeStored(NAME, now.length === 0 ? null : JSON.stringify(now.slice(0, MOST_PAGES)));
  },
});
