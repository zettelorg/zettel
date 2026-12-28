import { redirect } from "@tanstack/react-router";

import type { Me, SessionState } from "@/api/types";
import { safeNext } from "@/lib/local-path";
import { signedOutHere } from "@/lib/signed-out";

import { landing, placeLeft } from "./landing";

/** The person who is signed in, or a redirect to the page that comes first. */
export function requireMe(session: SessionState, href: string): Me {
  switch (session.state) {
    case "setup_required":
      throw redirect({ to: "/setup" });
    case "anonymous": {
      const next = safeNext(href)?.href ?? "/";
      throw redirect({
        to: "/login",
        search: { ...(next !== "/" && { next }), ...(signedOutHere() && { signed_out: true }) },
      });
    }
    case "authenticated":
      return session.me;
  }
}

/** The redirect from `/`: to where the installed app was last, or to the workspace used last. */
export function toStart(me: Me) {
  const place = placeLeft(me);
  return place === null ? redirect(landing(me)) : redirect({ href: place.href });
}
