/**
 * Stands at every way a page has out of its window: going to another address, being sent on by a server,
 * asking for a new window, and `<webview>`. It is put on all web contents that the app ever makes, so a
 * window that somebody forgets to guard cannot exist.
 *
 * A step that cannot be decided, because of an error here or because the contents are none of ours, does
 * not happen. And the shell loads no address that a page gave it: either the browser goes on with the
 * navigation that the page began, which says who began it, or nothing is loaded.
 */
import {
  app,
  type Event,
  type WebContents,
  type WebContentsWillNavigateEventParams,
} from "electron";

import { isPress, type Asked, type Input } from "./inputs.ts";
import {
  arrivedAt,
  asks,
  asksForWindow,
  type Asker,
  begun,
  moved,
  pressed,
  sentOn,
  stopped,
  type Step,
} from "./navigation.ts";
import { openFor } from "./outside.ts";
import { complain, safely } from "./safely.ts";
import type { SignInRequest } from "./sign-in/request.ts";
import { sayWhere, whatIs, type ServerWindow } from "./windows.ts";

/** What a step leads to that is not the page's own to do. */
export interface Ways {
  /** A window whose first page was sent on to another place has nothing to show. */
  readonly lost: (window: ServerWindow) => void;
  /** A window that is at an address which nothing let it go to is taken back to its server. */
  readonly astray: (window: ServerWindow) => void;
  /** The page of a window wants its person to sign in in the browser of the system. */
  readonly signIn: (window: ServerWindow, request: SignInRequest) => void;
  /** Whoever signs in there does it for no page any more: the page said so, or another one is shown, or none. */
  readonly noSignIn: (window: ServerWindow) => void;
}

/** Not from inside the event of the window that this is about. */
function later(what: string, run: () => void): void {
  setImmediate(safely(what, run));
}

/**
 * Does what a step says is done outside the page, and tells whether the page itself may go on. An address
 * goes to the system's browser for who asked, if a press of the person covers that (`inputs.ts`).
 */
function take(step: Step, window: ServerWindow, ways: Ways, asked: Asked): "go on" | "stop" {
  switch (step.kind) {
    case "stay":
      return "go on";
    case "outside":
      openFor(window.inputs, step.link, asked);
      return "stop";
    case "sign_in":
      ways.signIn(window, step.request);
      return "stop";
    case "no_sign_in":
      ways.noSignIn(window);
      return "stop";
    case "nothing":
      return "stop";
    case "lost":
      later("a window that has nothing to show", () => {
        ways.lost(window);
      });
      return "stop";
  }
}

/** The window of these contents, if it shows a server. The screen that chooses one goes nowhere. */
function serverWindow(contents: WebContents): ServerWindow | null {
  const window = whatIs(contents);
  return window === null || window.kind === "picker" ? null : window;
}

/** Who moves the window: something in it, which begins a navigation, or a server, which sends one on. */
type Mover = Asker | "server";

function judged(window: ServerWindow, target: string, by: Mover): Step {
  const { address } = window.server;
  if (by === "server") return sentOn(target, address, window.journey);
  const { step, then } = asks(target, address, window.journey, by);
  window.journey = then;
  return step;
}

/** Whether the page of the window began this itself. Whatever else did, or nothing known, is a frame. */
function askerOf(contents: WebContents, details: WebContentsWillNavigateEventParams): Asker {
  const own = details.initiator?.frameTreeNodeId === contents.mainFrame.frameTreeNodeId;
  return own ? "page" : "frame";
}

function leaving(
  contents: WebContents,
  details: Event<WebContentsWillNavigateEventParams>,
  mover: "inside" | "server",
  ways: Ways,
): void {
  // A frame in the page goes where the page's own policy lets it. The window stays where it is.
  if (!details.isMainFrame) return;
  let verdict: "go on" | "stop" = "stop";
  try {
    const window = serverWindow(contents);
    // A server that sends a navigation on has not begun it: whoever did is still who asks.
    const asker = askerOf(contents, details);
    const by = mover === "server" ? mover : asker;
    if (window !== null) verdict = take(judged(window, details.url, by), window, ways, asker);
  } catch (error) {
    complain("a navigation could not be judged", error);
  }
  if (verdict === "stop") details.preventDefault();
}

function asksForNew(contents: WebContents, target: string, ways: Ways): void {
  const window = serverWindow(contents);
  // The browser says where a new window is to go, and not who asks for it.
  if (window !== null) take(asksForWindow(target, window.server.address), window, ways, "unknown");
}

/** Keeps the window's place up to date, and judges where it is: see `Journey`. */
function arrived(contents: WebContents, address: string, ways: Ways): void {
  const window = serverWindow(contents);
  if (window === null) return;
  // Whatever was pressed on the page before this one was not pressed on this one.
  window.inputs.left();
  // Nor does this one wait for what that one began.
  ways.noSignIn(window);
  const arrival = arrivedAt(address, window.server.address, window.journey);
  switch (arrival) {
    case "home":
    case "away":
      window.journey = arrival;
      break;
    case "astray":
      window.journey = "home";
      later("a window that is where it may not be", () => {
        ways.astray(window);
      });
      break;
    case "lost":
      later("a window that has nothing to show", () => {
        ways.lost(window);
      });
      break;
  }
  sayWhere(contents);
}

/** What the window's own page does besides going somewhere, as far as its journey hears of it. */
function watchJourney(contents: WebContents): void {
  const change = (
    what: string,
    next: (journey: ServerWindow["journey"]) => ServerWindow["journey"],
  ) =>
    safely(what, () => {
      const window = serverWindow(contents);
      if (window !== null) window.journey = next(window.journey);
    });
  const began = change("a navigation that begins", begun);
  contents.on("did-start-navigation", (details) => {
    if (details.isMainFrame && !details.isSameDocument) began();
  });
  const within = change("moving within a page", moved);
  contents.on("did-navigate-in-page", (_event, _address, topFrame) => {
    if (topFrame) within();
  });
  contents.on("did-stop-loading", change("a window that has stopped loading", stopped));
}

/**
 * Counts what a person presses in a window, wherever in it: the page, or a frame of another site. Whose
 * press it was, the page says (`ipc.ts`). And whatever the person presses, they have gone on to something
 * else: a word of the server for a sign-in that the page has not used by then is gone.
 */
function watchInputs(contents: WebContents): void {
  const saw = safely("an input", (input: Input) => {
    const window = isPress(input) ? serverWindow(contents) : null;
    if (window === null) return;
    window.inputs.saw();
    window.journey = pressed(window.journey);
  });
  contents.on("before-mouse-event", (_event, { type }) => {
    saw({ type, repeated: false });
  });
  contents.on("before-input-event", (_event, { type, isAutoRepeat }) => {
    saw({ type, repeated: isAutoRepeat });
  });
  contents.on("input-event", (_event, { type, modifiers }) => {
    saw({ type, repeated: modifiers?.includes("isautorepeat") ?? false });
  });
}

export function guard(contents: WebContents, ways: Ways): void {
  // Once they are gone, nothing says any more whose these contents were.
  let shown: ServerWindow | null = null;
  contents.on("will-navigate", (details) => {
    leaving(contents, details, "inside", ways);
  });
  contents.on("will-redirect", (details) => {
    leaving(contents, details, "server", ways);
  });
  contents.on("will-attach-webview", (event) => {
    event.preventDefault();
  });
  contents.setWindowOpenHandler(({ url }) => {
    try {
      asksForNew(contents, url, ways);
    } catch (error) {
      complain("a new window could not be judged", error);
    }
    return { action: "deny" };
  });
  contents.on(
    "did-navigate",
    safely("arriving at a page", (_event, address) => {
      shown = serverWindow(contents);
      arrived(contents, address, ways);
    }),
  );
  contents.once(
    "destroyed",
    safely("a window that is gone", () => {
      if (shown !== null) ways.noSignIn(shown);
    }),
  );
  watchJourney(contents);
  watchInputs(contents);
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
