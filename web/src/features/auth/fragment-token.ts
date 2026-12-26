import { useLocation, useRouter } from "@tanstack/react-router";
import { useEffect, useMemo } from "react";

/** What a page found where its link carries a token: after the `#` of its address. */
export type LinkToken<Token> =
  /**
   * `serial` counts the links this page has read. It tells two links apart where the token itself
   * must not appear, as in a query key.
   */
  | { status: "present"; token: Token; serial: number }
  /** The address had no fragment: somebody typed it, or a program cut the link short. */
  | { status: "absent" }
  /** There is a fragment, but no token could look like it. */
  | { status: "malformed" };

/**
 * The secret of a setup, reset or invite link, read from the fragment, which is never sent to a
 * server and stays out of its logs. `parse` is `(raw) => parseText("InviteToken", raw)`.
 *
 * The page reads it once. The fragment then leaves the address bar, so that the secret is in no
 * history entry, no bookmark and no screenshot, and the page keeps it in memory: one that is drawn
 * anew still has it. `forget` drops it when it is used up.
 */
export function linkToken<Token>(parse: (raw: string) => Token | null) {
  let held: LinkToken<Token> = { status: "absent" };
  let links = 0;

  const read = (fragment: string): LinkToken<Token> => {
    const token = parse(fragment);
    if (token === null) return { status: "malformed" };
    const known = held.status === "present" && held.token === token ? held.serial : null;
    return { status: "present", token, serial: known ?? links + 1 };
  };

  return {
    useToken(): LinkToken<Token> {
      const router = useRouter();
      const fragment = useLocation({ select: ({ hash }) => hash });
      const path = useLocation({ select: ({ pathname, searchStr }) => pathname + searchStr });
      const found = useMemo(() => (fragment === "" ? null : read(fragment)), [fragment]);

      useEffect(() => {
        if (found === null) return;
        held = found;
        if (found.status === "present") links = found.serial;
        // `history.replaceState` in a browser: Back does not bring the secret back either.
        router.history.replace(path);
      }, [found, path, router]);

      return found ?? held;
    },
    forget(): void {
      held = { status: "absent" };
    },
  };
}
