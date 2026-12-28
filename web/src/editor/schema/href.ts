import { Mark, mergeAttributes } from "@tiptap/core";

import { parseHref } from "@/api/href";

export { parseHref };

/**
 * Tiptap's link also stores target, rel, class and title in the document, and brings a parser for
 * addresses in text. This one stores `href` only, and nobody else's address is trusted: a mark whose
 * address is refused stays in the document and is drawn without it.
 */
export const Link = Mark.create({
  name: "link",
  priority: 1000,
  inclusive: false,
  addAttributes: () => ({
    href: {
      default: null,
      parseHTML: (element) => parseHref(element.getAttribute("href")),
      renderHTML: ({ href }) => {
        const address = parseHref(href);
        return address === null ? {} : { href: address };
      },
    },
  }),
  parseHTML: () => [
    { tag: "a[href]", getAttrs: (a) => parseHref(a.getAttribute("href")) !== null && null },
  ],
  renderHTML: ({ HTMLAttributes }) => [
    "a",
    mergeAttributes(HTMLAttributes, { rel: "noopener noreferrer nofollow" }),
    0,
  ],
});
