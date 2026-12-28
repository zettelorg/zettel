import { parseId, parseText } from "@/api/boundary";
import type { PageId, PublicLinkSecret } from "@/api/types";

/** Where the pages of public links are. */
const ROOT = "/shared/";

/**
 * Whether an address is that of a public link, whatever follows: it is the visitor's then, and
 * the app that members use is not started for it.
 */
export const isVisit = (pathname: string): boolean => pathname.startsWith(ROOT);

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
