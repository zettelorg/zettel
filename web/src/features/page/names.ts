import type { PageNode } from "@/api/types";

/** What a page without a title is called wherever it is named. */
export const UNTITLED = "Untitled";

/** The title of a page as it is shown where it cannot be typed over. */
export const shownName = (title: string) => (title.trim() === "" ? UNTITLED : title.trim());

/** How a page is called in a sentence. */
export const called = ({ title }: Pick<PageNode, "title">) =>
  title === "" ? "this untitled page" : `“${title}”`;
