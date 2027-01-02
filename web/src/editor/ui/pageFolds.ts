import type { PageId } from "@/api/types";
import { readStored, writeStored } from "@/lib/storage";

import type { KeptFolds } from "../flat/outlinePlugin";

const NAME = "folds";
/** Of how many pages it is kept what is folded. The ones that were folded last stay. */
const MOST_PAGES = 200;

type Pages = [page: string, ids: string[]][];

/** The texts of a list, whatever it is. */
function textsOf(list: unknown): string[] {
  const all: unknown[] = Array.isArray(list) ? list : [];
  return all.filter((one) => typeof one === "string");
}

/** What is kept, whatever is stored there: another version, or a person, can have written anything. */
function stored(): Pages {
  let pages: unknown;
  try {
    pages = JSON.parse(readStored(NAME) ?? "[]");
  } catch {
    return [];
  }
  const all: unknown[] = Array.isArray(pages) ? pages : [];
  return all.flatMap((entry): Pages => {
    const both: unknown[] = Array.isArray(entry) ? entry : [];
    const [page, ids] = both;
    return typeof page === "string" ? [[page, textsOf(ids)]] : [];
  });
}

/**
 * Which toggles and headings of a page this person has folded. That is theirs and not the page's, so it is in this browser, is
 * told to nobody, and goes when they sign out.
 */
export const pageFolds = (page: PageId): KeptFolds => ({
  read: () => stored().find(([one]) => one === page)?.[1] ?? [],
  change: (closed, opened) => {
    // What is stored now, and not what this tab has read once: another one may have folded something since.
    const pages = stored();
    const others = pages.filter(([one]) => one !== page);
    const before = pages.find(([one]) => one === page)?.[1] ?? [];
    const ids = [...new Set([...before, ...closed])].filter((id) => !opened.includes(id));
    const now: Pages = ids.length === 0 ? others : [[page, ids], ...others];
    writeStored(NAME, now.length === 0 ? null : JSON.stringify(now.slice(0, MOST_PAGES)));
  },
});
