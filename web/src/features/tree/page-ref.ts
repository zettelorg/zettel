import { parseId } from "@/api/boundary";
import type { PageId, PageNode } from "@/api/types";

/** How much of a title an address shows. */
const LONGEST_SLUG = 60;

/** The title as it reads in an address: its letters and digits, of any script, with hyphens between. */
function slugOf(title: string): string {
  const words = title.toLowerCase().match(/[\p{L}\p{N}\p{M}]+/gu) ?? [];
  let slug = "";
  for (const word of words) {
    const longer = slug === "" ? word : `${slug}-${word}`;
    if (longer.length > LONGEST_SLUG) break;
    slug = longer;
  }
  return slug;
}

/**
 * What stands for a page in its address, `/w/$slug/p/$pageRef`: its title for people to read,
 * then the 32 hex digits of its id. Only the digits count, so a page keeps its address when it
 * is renamed, and an address with an old title still leads to it.
 */
export function pageRef({ id, title }: Pick<PageNode, "id" | "title">): string {
  const digits = id.replaceAll("-", "");
  const slug = slugOf(title);
  return slug === "" ? digits : `${slug}-${digits}`;
}

/** The page an address names, or `null` when its last 32 characters are not an id. */
export function pageIdOf(ref: string): PageId | null {
  const digits = ref.slice(-32);
  if (!/^[0-9a-f]{32}$/i.test(digits)) return null;
  const parts = [
    digits.slice(0, 8),
    digits.slice(8, 12),
    digits.slice(12, 16),
    digits.slice(16, 20),
  ];
  return parseId("PageId", [...parts, digits.slice(20)].join("-"));
}

/**
 * The address of a page in the workspace `slug`, for the `href` of a link that is drawn very
 * often: the same text the router makes of `/w/$slug/p/$pageRef`, without asking the router.
 */
export function pagePath(slug: string, page: Pick<PageNode, "id" | "title">): string {
  return `/w/${encodeURIComponent(slug)}/p/${encodeURIComponent(pageRef(page))}`;
}
