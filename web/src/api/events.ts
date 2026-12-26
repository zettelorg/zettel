import { onErase } from "@/lib/erasers";

import { socketEvent } from "./boundary";
import { openSocket } from "./client";
import { behaviourOf } from "./errors";
import { request } from "./request";
import type { WorkspaceEvent, WorkspaceId } from "./types";

/** Why the events of a workspace ended for good. */
export type EventsEnd = "signed_out" | "removed" | "deleted";

/** One handler per event, and one for the end. Handlers may run at any time until `close()`. */
export type EventHandlers = {
  [Type in WorkspaceEvent["type"]]: (event: Extract<WorkspaceEvent, { type: Type }>) => void;
} & { closed(why: EventsEnd): void };

/** The close codes after which coming back is pointless. Any other code is worth another try. */
const endings: Partial<Record<number, EventsEnd>> = {
  4401: "signed_out",
  4403: "removed",
  4404: "deleted",
};

const longestWait = 30_000;
/** A connection that held this long was a good one, so the next failure is a first one again. */
const goodConnection = 60_000;
const wasGood = (openedAt: number | null) =>
  openedAt !== null && Date.now() - openedAt >= goodConnection;

/** 1, 2, 4, 8, 16, 30 s, each times a random 0.5 to 1.5, so that clients do not return as one. */
function backoff(failures: number): number {
  return Math.min(1000 * 2 ** failures, longestWait) * (0.5 + Math.random());
}

function dispatch(on: EventHandlers, event: WorkspaceEvent): void {
  switch (event.type) {
    case "ready":
      on.ready(event);
      break;
    case "resync":
      on.resync(event);
      break;
    case "pages_changed":
      on.pages_changed(event);
      break;
    case "pages_removed":
      on.pages_removed(event);
      break;
    case "tree_changed":
      on.tree_changed(event);
      break;
    case "access_changed":
      on.access_changed(event);
      break;
    case "spaces_changed":
      on.spaces_changed(event);
      break;
    case "members_changed":
      on.members_changed(event);
      break;
    case "workspace_changed":
      on.workspace_changed(event);
      break;
    case "favorites_changed":
      on.favorites_changed(event);
      break;
    case "tags_changed":
      on.tags_changed(event);
      break;
  }
}

/**
 * A browser does not tell why a WebSocket was refused: a session that ended overnight looks like a
 * server that is down. Asking for the workspace tells them apart. `null` means: try again.
 */
async function whyRefused(workspace: WorkspaceId): Promise<EventsEnd | null> {
  try {
    await request("GET /api/workspaces/{workspace_id}", { path: { workspace_id: workspace } });
    return null;
  } catch (error) {
    const behaviour = behaviourOf(error);
    if (behaviour === "sign_in") return "signed_out";
    return behaviour === "page" ? "removed" : null;
  }
}

/** Calls `wake` when the network is back, and when someone looks at the tab again. */
function onWake(wake: () => void, signal: AbortSignal): void {
  const onVisibility = () => {
    if (document.visibilityState === "visible") wake();
  };
  window.addEventListener("online", wake, { signal });
  document.addEventListener("visibilitychange", onVisibility, { signal });
}

/** How to open the sockets again that ended with their session. */
const waitingForSignIn = new Set<() => void>();
/** How often someone has signed in again under this page. */
let signIns = 0;

/** The same person has a session again, so every socket that ended for want of one goes on. */
export function resumeWorkspaceEvents(): void {
  signIns += 1;
  const waiting = [...waitingForSignIn];
  waitingForSignIn.clear();
  for (const connect of waiting) connect();
}

/**
 * Connects once the person has signed in again, and `true` until then. If they have since the
 * socket was opened, it ended with the session before that, and the new one is tried at once.
 */
function waitForSignIn(connect: () => void, signInsBefore: number): boolean {
  if (signIns === signInsBefore) {
    waitingForSignIn.add(connect);
    return true;
  }
  connect();
  return false;
}

/**
 * Listens to what changes in a workspace, and reconnects by itself until `close()` or one of the
 * reasons in `closed`. A message it cannot read counts as `resync`: something changed, and only a
 * full refetch is sure to include it. Load data on `ready`, not before, so that no change is lost
 * in between. After `closed("signed_out")` it goes on by itself, with a new `ready`, once the same
 * person has signed in again. It ends without a word when the person's data is erased from this
 * browser.
 */
export function openWorkspaceEvents(workspace: WorkspaceId, on: EventHandlers): { close(): void } {
  const stop = new AbortController();
  let socket: WebSocket | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let failures = 0;

  const ended = async (code: number, openedAt: number | null, signInsBefore: number) => {
    if (wasGood(openedAt)) failures = 0;
    const why = endings[code] ?? (openedAt === null ? await whyRefused(workspace) : null);
    if (stop.signal.aborted) return;
    if (why === null) {
      timer = setTimeout(connect, backoff(failures));
      failures += 1;
    } else if (why !== "signed_out" || waitForSignIn(connect, signInsBefore)) {
      on.closed(why);
    }
  };

  /** The wait is for a server that is down. A network or a person that is back ends it. */
  const stopWaiting = () => {
    if (timer === undefined) return;
    clearTimeout(timer);
    connect();
  };

  function connect(): void {
    let openedAt: number | null = null;
    const signInsBefore = signIns;
    timer = undefined;
    socket = openSocket(`/api/workspaces/${encodeURIComponent(workspace)}/events`);
    const { signal } = stop;
    socket.addEventListener("open", () => (openedAt = Date.now()), { signal });
    socket.addEventListener(
      "message",
      ({ data }: MessageEvent<unknown>) => dispatch(on, socketEvent(data) ?? { type: "resync" }),
      { signal },
    );
    socket.addEventListener("close", ({ code }) => void ended(code, openedAt, signInsBefore), {
      signal,
    });
  }

  const close = () => {
    stop.abort();
    clearTimeout(timer);
    waitingForSignIn.delete(connect);
    socket?.close(1000);
    forget();
  };
  const forget = onErase(close);

  onWake(stopWaiting, stop.signal);
  connect();
  return { close };
}
