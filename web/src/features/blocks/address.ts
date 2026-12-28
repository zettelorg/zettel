import { parseId } from "@/api/boundary";
import { parseHref } from "@/api/href";

import type { BlockSources } from "./sources";

/** Where a link in a text leads for this reader. */
export interface Address {
  href: string;
  /** Another site: it opens in a tab of its own, and learns nothing of this one. */
  isOutside: boolean;
}

/** The two forms of an address that lead into this workspace, with the id that each has. */
const INSIDE = /^zettel:(page|file)\/(.+)$/;

function inside(kind: string, id: string, sources: BlockSources): string | null {
  if (kind === "page") {
    const page = parseId("PageId", id);
    return page === null ? null : (sources.page(page)?.href ?? null);
  }
  const file = parseId("FileId", id);
  return file === null ? null : sources.file(file, "inline");
}

/**
 * The address a link is drawn with, or `null` when it gets none and is drawn as its words: a page
 * that the reader may not open, and anything that the server would not store (`parseHref`).
 * Nothing else is ever put into an `href`, whatever a document says.
 */
export function addressOf(raw: string, sources: BlockSources): Address | null {
  const href = parseHref(raw);
  if (href === null) return null;
  const own = INSIDE.exec(href);
  if (own === null) return { href, isOutside: /^https?:/i.test(href) };
  const [, kind = "", id = ""] = own;
  const address = inside(kind, id, sources);
  return address === null ? null : { href: address, isOutside: false };
}
