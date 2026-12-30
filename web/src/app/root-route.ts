import { createRootRoute } from "@tanstack/react-router";

import { takeLinkFragment } from "@/lib/link-fragment";

import { askEarly } from "./ask-early";
import * as code from "./code";
import { restoreCache } from "./persist";
import { RootLayout } from "./root-layout";
import { latestSession } from "./session";

/** Around every screen there is. */
export const root = createRootRoute({
  beforeLoad: async ({ location }) => {
    // Before anything is asked or loaded, so that the secret of a link is gone from the address
    // even when the server does not answer.
    takeLinkFragment(location);
    askEarly(location.pathname, code);
    // Who is signed in may be on this browser's disk, with the pages they were looking at.
    await restoreCache();
    return { session: await latestSession() };
  },
  component: RootLayout,
});
