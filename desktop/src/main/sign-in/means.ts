/** What a sign-in in the browser of the system does with the rest of the app and with the system. */
import type { BrowserWindow } from "electron";

import { bring } from "../ask.ts";
import { tell } from "../asking.ts";
import { openOutside } from "../outside.ts";
import { complain } from "../safely.ts";
import { sessionOf } from "../sessions.ts";
import type { ServerWindow } from "../windows.ts";
import { goAnew } from "../within.ts";

import { endOf } from "./claim.ts";
import { listen } from "./listener.ts";
import { Trips } from "./trips.ts";

/** How long the server has to say what a code is worth. */
const PATIENCE_MS = 30_000;

/** What is known of the windows of the app: the one that is meant, if it is still there. */
type WindowOf = (from: ServerWindow) => BrowserWindow | null;

/** The sign-ins of all windows. A window whose sign-in is over is brought up, and its page goes on. */
export function tripsOf(windowOf: WindowOf, bringUp: (window: BrowserWindow) => void): Trips {
  return new Trips({
    listen,
    open: (link) => {
      openOutside(link, () => {
        tell(
          "Your browser could not be opened.",
          "Zettel signs you in there. Look in the settings of your system which browser it opens, and try again.",
        );
      });
    },
    claim: async ({ server }, claim, signal) => {
      const within = AbortSignal.any([signal, AbortSignal.timeout(PATIENCE_MS)]);
      return endOf(await bring(sessionOf(server), server.address, claim, within));
    },
    goOn: (from, at) => {
      const window = windowOf(from);
      if (window === null) return;
      bringUp(window);
      goAnew(window.webContents.mainFrame, from.server.address, at);
    },
    complain,
  });
}
