import { pagePath } from "@/api/page-ref";
import type { PageNode } from "@/api/types";
import { showToast } from "@/ui";

/**
 * Puts the whole address of a page on the clipboard, and says whether that worked: a browser can
 * refuse, as one does on a page that is not served over HTTPS. `hash` is what the address shows on
 * the page, such as one thread of its comments.
 */
export async function copyPageLink(
  slug: string,
  page: Pick<PageNode, "id" | "title">,
  hash: string | null = null,
) {
  const address = new URL(pagePath(slug, page), window.location.href);
  if (hash !== null) address.hash = hash;
  try {
    await navigator.clipboard.writeText(address.href);
    showToast({ title: "Link copied" });
  } catch {
    showToast({ title: "The link could not be copied.", tone: "danger" });
  }
}
