import { parseId } from "@/api/boundary";
import { parseHref } from "@/api/href";
import type { FileId, PageId } from "@/api/types";

import type { BlockSources } from "./sources";

/** Where a link in a text leads for this reader. */
export interface Address {
  href: string;
  /** Another site: it opens in a tab of its own, and learns nothing of this one. */
  isOutside: boolean;
}

/** The two forms of an address that lead into this workspace, with the id that each has. */
const INSIDE = /^zettel:(page|file)\/(.+)$/;

/** Where a link to a page leads, or `null` for a page that this reader may not open. */
export const pageAddress = (page: PageId, sources: BlockSources): string | null =>
  sources.page(page)?.href ?? null;

/** Where a link to a file leads, which the browser shows if it safely can. */
export const fileAddress = (file: FileId, sources: BlockSources): string | null =>
  sources.file(file, "inline");

function inside(kind: string, id: string, sources: BlockSources): string | null {
  if (kind === "page") {
    const page = parseId("PageId", id);
    return page === null ? null : pageAddress(page, sources);
  }
  const file = parseId("FileId", id);
  return file === null ? null : fileAddress(file, sources);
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
