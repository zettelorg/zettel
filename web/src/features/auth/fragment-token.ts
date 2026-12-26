import { useMemo } from "react";

import { forgetLinkFragment, useLinkFragment, type LinkPath } from "@/lib/link-fragment";

/** What a page found where its link carries a token: after the `#` of its address. */
export type LinkToken<Token> =
  /**
   * `serial` counts the links this document has read. It tells two links apart where the token
   * itself must not appear, as in a query key, and gives a page that is drawn for a new link a new
   * start.
   */
  | { status: "present"; token: Token; serial: number }
  /** The address had no fragment: somebody typed it, or a program cut the link short. */
  | { status: "absent" }
  /** There is a fragment, but no token could look like it. */
  | { status: "malformed"; serial: number };

const absent = { status: "absent" } as const;

/**
 * For the `key` of what a page draws for its link: another link, pasted into the same tab, then
 * starts the page anew, whatever the last one ended with.
 */
export function linkKey(link: LinkToken<unknown>): number {
  return link.status === "absent" ? 0 : link.serial;
}

/**
 * The secret of a setup, reset or invite link: `linkToken("/invite", (raw) =>
 * parseText("InviteToken", raw))`. The fragment has left the address before any page is drawn
 * (`takeLinkFragment`), and is kept in memory: a page that is drawn anew still has its token.
 * `forget` drops it when it is used up.
 */
export function linkToken<Token>(path: LinkPath, parse: (raw: string) => Token | null) {
  return {
    useToken(): LinkToken<Token> {
      const fragment = useLinkFragment(path);
      return useMemo(() => {
        if (fragment === null) return absent;
        const token = parse(fragment.text);
        const { serial } = fragment;
        return token === null
          ? { status: "malformed", serial }
          : { status: "present", token, serial };
      }, [fragment]);
    },
    forget: () => forgetLinkFragment(path),
  };
}
