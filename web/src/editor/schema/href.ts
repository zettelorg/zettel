import { Mark, mergeAttributes } from "@tiptap/core";

import { limits } from "@/api/limits";

const short = new RegExp(`^.{1,${limits.link_chars}}$`, "su");

/** White space, control characters and text direction. Browsers drop some of them from an address. */
const forbidden = /[\p{White_Space}\p{Cc}\u2028-\u202e\u2066-\u2069]/u;

const allowed = [
  /^https?:\/\/[^/\\?#]/i,
  /^(?:mailto|tel):./i,
  /^zettel:(?:page|file)\/[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/,
  /^zettel:(?:page|file)\/[\dA-F]{8}(?:-[\dA-F]{4}){3}-[\dA-F]{12}$/,
];

/**
 * The address when a link may lead there. Some others run code, or open a program. The server has
 * the same rule, and both are tested with the same cases.
 */
export const parseHref = (raw: unknown): string | null =>
  typeof raw === "string" &&
  short.test(raw) &&
  !forbidden.test(raw) &&
  allowed.some((form) => form.test(raw))
    ? raw
    : null;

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
