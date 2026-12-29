/**
 * Stands at every way a page has out of its window: going to another address, being sent on by a server,
 * asking for a new window, and `<webview>`. It is put on all web contents that the app ever makes, so a
 * window that somebody forgets to guard cannot exist.
 *
 * A step that cannot be decided, because of an error here or because the contents are none of ours, does
 * not happen.
 */
import {
  app,
  type Event,
  type WebContents,
  type WebContentsWillNavigateEventParams,
} from "electron";

import type { ServerPath } from "../shared/bridge.ts";

import { arrivedAt, decide, decideNewWindow, type Step } from "./navigation.ts";
import { openOutside } from "./outside.ts";
import { complain, safely } from "./safely.ts";
import type { Remembered } from "./store.ts";
import { whatIs, type ServerWindow } from "./windows.ts";

/** What a step leads to that is not the page's own to do. */
export interface Ways {
  /** Shows a page of a server in its main window. */
  readonly showInside: (server: Remembered, at: ServerPath) => void;
  /** A window whose first page was sent on to another place has nothing to show. */
  readonly lost: (window: ServerWindow) => void;
}

/** Does what a step says is done outside the page, and tells whether the page itself may go on. */
function take(step: Step, window: ServerWindow, ways: Ways): "go on" | "stop" {
  switch (step.kind) {
    case "stay":
      return "go on";
    case "outside":
      openOutside(step.link);
      return "stop";
    case "inside":
      ways.showInside(window.server, step.at);
      return "stop";
    case "nothing":
      return "stop";
    case "lost":
      // Not from inside the event of the window that this takes away.
      setImmediate(
        safely("a window that has nothing to show", () => {
          ways.lost(window);
        }),
      );
      return "stop";
  }
}

/** The window of these contents, if it shows a server. The screen that chooses one goes nowhere. */
function serverWindow(contents: WebContents): ServerWindow | null {
  const window = whatIs(contents);
  return window === null || window.kind === "picker" ? null : window;
}

function leaving(
  contents: WebContents,
  details: Event<WebContentsWillNavigateEventParams>,
  ways: Ways,
): void {
  // A frame in the page goes where the page's own policy lets it. The window stays where it is.
  if (!details.isMainFrame) return;
  let verdict: "go on" | "stop" = "stop";
  try {
    const window = serverWindow(contents);
    if (window !== null) {
      const step = decide(details.url, window.server.address, window.journey);
      verdict = take(step, window, ways);
    }
  } catch (error) {
    complain("a navigation could not be judged", error);
  }
  if (verdict === "stop") details.preventDefault();
}

function asksForWindow(contents: WebContents, target: string, ways: Ways): void {
  const window = serverWindow(contents);
  if (window === null) return;
  take(decideNewWindow(target, window.server.address, window.journey), window, ways);
}

/** Keeps the window's place up to date: see `Journey`. */
function arrived(contents: WebContents, address: string): void {
  const window = serverWindow(contents);
  if (window !== null) window.journey = arrivedAt(address, window.server.address);
}

function movedWithinPage(contents: WebContents, topFrame: boolean): void {
  const window = serverWindow(contents);
  if (!topFrame || window === null) return;
  // The page went on with something else, so the sign-in that was begun is not what comes next.
  if (window.journey === "armed") window.journey = "home";
}

export function guard(contents: WebContents, ways: Ways): void {
  contents.on("will-navigate", (details) => {
    leaving(contents, details, ways);
  });
  contents.on("will-redirect", (details) => {
    leaving(contents, details, ways);
  });
  contents.on("will-attach-webview", (event) => {
    event.preventDefault();
  });
  contents.setWindowOpenHandler(({ url }) => {
    try {
      asksForWindow(contents, url, ways);
    } catch (error) {
      complain("a new window could not be judged", error);
    }
    return { action: "deny" };
  });
  contents.on(
    "did-navigate",
    safely("arriving at a page", (_event, address) => {
      arrived(contents, address);
    }),
  );
  contents.on(
    "did-navigate-in-page",
    safely("moving within a page", (_event, _address, topFrame) => {
      movedWithinPage(contents, topFrame);
    }),
  );
}

/**
 * A certificate of this person goes to the chosen server only, if it asks for one. Without this, Electron
 * hands the first one in the system's store to whatever asks: a frame in a page, or a provider of sign-ins.
 */
export function refuseCertificatesOfOthers(): void {
  app.on("select-client-certificate", (event, contents, address, _list, choose) => {
    let ours = false;
    try {
      const window = contents === null ? null : serverWindow(contents);
      ours = window?.server.address.holds(address) ?? false;
    } catch (error) {
      complain("a request for a certificate could not be judged", error);
    }
    if (ours) return;
    event.preventDefault();
    choose();
  });
}
