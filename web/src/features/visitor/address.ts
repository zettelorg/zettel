import { parseId, parseText } from "@/api/boundary";
import type { PageId, PublicLinkSecret } from "@/api/types";
import type { Leaving } from "@/features/blocks";

/** Where the pages of public links are. */
const ROOT = "/shared/";

/**
 * Whether an address is that of a public link, whatever follows: it is the visitor's then, and
 * the app that members use is not started for it.
 */
export const isVisit = (pathname: string): boolean => pathname.startsWith(ROOT);

/**
 * Whether an address leads into the app of the server at `origin`: anywhere on it but the pages
 * of public links. The rule is the server's (`leads_inside` in
 * `crates/server/src/public/text.rs`), which takes such a link out of a text before a visitor
 * gets it: it would lead them nowhere, and may say what a workspace is called. This is the same
 * rule once more, for a link that came all the same, and `leads-inside.json` holds the cases
 * that the tests of both read.
 */
export function leadsInside(address: string, origin: string): boolean {
  const url = parsed(address);
  return url !== null && url.origin === origin && !url.pathname.startsWith(ROOT);
}

function parsed(address: string): URL | null {
  try {
    return new URL(address);
  } catch {
    return null;
  }
}

/**
 * What a visitor is told of a link to an address of the web. One into the app of this site is
 * not drawn as a link. Another public link of this site is a page like the one that is read, and
 * leaves nothing. Everything else leaves, and says so: the text is a stranger's under the address
 * of this site, and can look like a page of it.
 */
export function leavingOf(address: string, origin: string): Leaving {
  if (leadsInside(address, origin)) return "refused";
  return parsed(address)?.origin === origin ? "plain" : "marked";
}

/** What an address under `/shared/` asks for. */
export type Visit =
  /** A page that the link shows. `page` is `null` for the one that the link was made for. */
  | { is: "page"; secret: PublicLinkSecret; page: PageId | null }
  /** A link, and after it something that is no page. */
  | { is: "no_page"; secret: PublicLinkSecret }
  /** Nothing that could be a link. The server is not asked: it would say the same. */
  | { is: "no_link" };

/**
 * Reads the address of a public link: `/shared/<secret>` and `/shared/<secret>/<page id>`. The
 * secret is checked here and nowhere else, so whatever is sent to the server has its form.
 */
export function visitOf(pathname: string): Visit {
  if (!isVisit(pathname)) return { is: "no_link" };
  const [first, second, ...rest] = pathname.slice(ROOT.length).replace(/\/$/, "").split("/");
  const secret = parseText("PublicLinkSecret", first);
  if (secret === null) return { is: "no_link" };
  if (second === undefined) return { is: "page", secret, page: null };
  const page = parseId("PageId", second);
  return page === null || rest.length > 0
    ? { is: "no_page", secret }
    : { is: "page", secret, page };
}

/** The address of a page that a link shows; without a page, of the one the link was made for. */
export const hrefOf = (secret: PublicLinkSecret, page: PageId | null): string =>
  page === null ? `${ROOT}${secret}` : `${ROOT}${secret}/${page}`;
