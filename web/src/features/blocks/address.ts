import { parseId } from "@/api/boundary";

import type { BlockSources } from "./sources";

/** Where a link in a text leads for this reader. */
export interface Address {
  href: string;
  /** Another site: it opens in a tab of its own, and learns nothing of this one. */
  isOutside: boolean;
}

const INSIDE = /^zettel:(page|file)\/([\da-f-]{36})$/i;
const OUTSIDE = /^(?:https?:\/\/[^/\\?#]|(?:mailto|tel):.)/i;

function inside(kind: string, id: string, sources: BlockSources): string | null {
  if (kind.toLowerCase() === "page") {
    const page = parseId("PageId", id);
    return page === null ? null : (sources.page(page)?.href ?? null);
  }
  const file = parseId("FileId", id);
  return file === null ? null : sources.file(file, "inline");
}

/**
 * The address a link is drawn with, or `null` when it gets none and is drawn as its words: a page
 * that the reader may not open, and anything that is not one of the forms the server stores
 * (`LinkHref`). Nothing else is ever put into an `href`, whatever a document says.
 */
export function addressOf(href: string, sources: BlockSources): Address | null {
  const own = INSIDE.exec(href);
  if (own !== null) {
    const [, kind = "", id = ""] = own;
    const address = inside(kind, id, sources);
    return address === null ? null : { href: address, isOutside: false };
  }
  return OUTSIDE.test(href) && !/\s/u.test(href)
    ? { href, isOutside: /^https?:/i.test(href) }
    : null;
}
