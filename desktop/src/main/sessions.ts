/**
 * Where the cookies and the storage of a server are, and what its pages may ask the browser for. Each
 * remembered server has a place of its own, so that forgetting one takes everything of it and nothing of
 * another.
 */
import { app, session, type Session, type WebContents } from "electron";

import { beginsSignIn, endsSession, showsServer, SIGN_OUT, told } from "./navigation.ts";
import { servePages } from "./pages.ts";
import { allowed, mayDownload } from "./permissions.ts";
import { complain, safely } from "./safely.ts";
import { serverPage, toldOf } from "./sender.ts";
import type { Remembered } from "./store.ts";
import { whatIs } from "./windows.ts";

const prepared = new WeakSet<Session>();

/** Whether the window of these contents shows a page of its server now. No window that is known: no. */
function onServer(contents: WebContents | null): boolean {
  const window = contents === null ? null : whatIs(contents);
  return window !== null && window.kind !== "picker" && showsServer(window.journey);
}

/** Refuses everything that `allowed` does not name, for every page in this session. */
function limit(place: Session, server: Remembered): void {
  place.setPermissionRequestHandler((contents, permission, decide, details) => {
    let may = false;
    try {
      const { requestingUrl: address, isMainFrame: topFrame } = details;
      may = allowed(
        permission,
        { address, topFrame, onServer: onServer(contents) },
        server.address,
      );
    } finally {
      decide(may);
    }
  });
  place.setPermissionCheckHandler((contents, permission, address, details) => {
    try {
      const asking = { address, topFrame: details.isMainFrame, onServer: onServer(contents) };
      return allowed(permission, asking, server.address);
    } catch {
      return false;
    }
  });
  place.setDevicePermissionHandler(() => false);
  place.on("will-download", (event, item) => {
    try {
      if (!mayDownload(item.getURL(), server.address)) event.preventDefault();
    } catch {
      event.preventDefault();
    }
  });
}

/**
 * Takes away every cookie of this place: those of the server, which has just ended its session, and
 * those of a provider that signed the person in here, in this window. Without that the provider's button
 * would sign the next person in as the one before, and nothing in the app could end it.
 */
function forgetWhoSignedIn(place: Session): void {
  place.clearStorageData({ storages: ["cookies"] }).catch((error: unknown) => {
    complain("the cookies of a session that has ended", error);
  });
}

/**
 * Notices that the server has begun a sign-in at a provider (`navigation.ts` says what follows from it),
 * and that it has signed somebody out. A session takes one such listener, so both are in this one.
 *
 * The word of the server counts only where its own page asked for it, from a script: the page of the
 * window, by its origin. A frame in the page that sends the same request opens nothing, whatever the
 * server answers it.
 */
function watchSignIn(place: Session, server: Remembered): void {
  place.webRequest.onCompleted(
    { urls: ["*://*/api/auth/sso/*", `*://*${SIGN_OUT}`] },
    safely("a finished request", (request) => {
      if (endsSession(request, server.address)) {
        forgetWhoSignedIn(place);
        return;
      }
      if (request.webContents === undefined || !beginsSignIn(request, server.address)) return;
      const asked = request.frame ?? null;
      if (asked === null || request.resourceType !== "xhr") return;
      const window = serverPage({ window: whatIs(request.webContents), frame: toldOf(asked) });
      if (window !== null) window.journey = told(window.journey);
    }),
  );
}

/** The session of a server, with its limits on it. */
export function sessionOf(server: Remembered): Session {
  const place = session.fromPartition(`persist:server-${server.id.text}`);
  if (!prepared.has(place)) {
    prepared.add(place);
    limit(place, server);
    watchSignIn(place, server);
  }
  return place;
}

/** Takes away everything that a server has left on this computer. */
export async function wipe(server: Remembered): Promise<void> {
  const place = sessionOf(server);
  await place.clearStorageData();
  await place.clearCache();
  await place.clearAuthCache();
}

/**
 * The session of the screen that chooses a server: it keeps nothing, may ask the browser for nothing, and
 * is the only one in which the pages of the app are served.
 */
export function pickerSession(): Session {
  const place = session.fromPartition("picker");
  if (!prepared.has(place)) {
    prepared.add(place);
    place.setPermissionRequestHandler((_contents, _permission, decide) => {
      decide(false);
    });
    place.setPermissionCheckHandler(() => false);
    place.setDevicePermissionHandler(() => false);
    place.on("will-download", (event) => {
      event.preventDefault();
    });
    servePages(place);
  }
  return place;
}

/**
 * Keeps Chromium from fetching a dictionary. Where the system does not check spelling itself, Chromium
 * fetches one from Google as soon as a session is made, and this app asks nobody but the chosen server. So
 * spelling is checked on macOS only, by the system. Having no language is what stops the fetch that a new
 * session has begun, and this has to be said before the first session is made.
 */
export function fetchNoDictionary(): void {
  app.on("session-created", (place) => {
    if (process.platform === "darwin") return;
    place.setSpellCheckerLanguages([]);
    place.setSpellCheckerEnabled(false);
  });
}
