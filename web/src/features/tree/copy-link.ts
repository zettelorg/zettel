import { pagePath } from "@/api/page-ref";
import type { PageNode } from "@/api/types";
import { showToast } from "@/ui";

/**
 * Puts the whole address of a page on the clipboard, and says whether that worked: a browser can
 * refuse, as one does on a page that is not served over HTTPS.
 */
export async function copyPageLink(slug: string, page: Pick<PageNode, "id" | "title">) {
  try {
    await navigator.clipboard.writeText(new URL(pagePath(slug, page), window.location.href).href);
    showToast({ title: "Link copied" });
  } catch {
    showToast({ title: "The link could not be copied.", tone: "danger" });
  }
}
