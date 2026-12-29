import { limits } from "./limits";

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
 * the same rule (`LinkHref`), and both are tested with the same cases. Whatever puts the address of
 * a document into the page asks here: the editor, and what draws blocks to be read.
 */
export const parseHref = (raw: unknown): string | null =>
  typeof raw === "string" &&
  short.test(raw) &&
  !forbidden.test(raw) &&
  allowed.some((form) => form.test(raw))
    ? raw
    : null;

const web = /^https?:/i;

/**
 * The address when it is one of the web, which a preview or a player can be shown of. The server
 * has the same rule (`WebLink`), tested with the same cases.
 */
export function parseWebLink(raw: unknown): string | null {
  const href = parseHref(raw);
  return href !== null && web.test(href) ? href : null;
}
