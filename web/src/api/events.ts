import { onErase } from "@/lib/erasers";

import { socketEvent } from "./boundary";
import { openSocket } from "./client";
import { behaviourOf } from "./errors";
import type { WorkspaceId } from "./pending";
import type { WorkspaceEvent } from "./pending-event";
import { request } from "./request";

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

/**
 * Listens to what changes in a workspace, and reconnects by itself until `close()` or one of the
 * reasons in `closed`. A message it cannot read counts as `resync`: something changed, and only a
 * full refetch is sure to include it. Load data on `ready`, not before, so that no change is lost
 * in between. It also ends, without a word, when the person's data is erased from this browser.
 */
export function openWorkspaceEvents(workspace: WorkspaceId, on: EventHandlers): { close(): void } {
  const stop = new AbortController();
  let socket: WebSocket | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let failures = 0;

  const ended = async (code: number, openedAt: number | null) => {
    if (openedAt !== null && Date.now() - openedAt >= goodConnection) failures = 0;
    const why = endings[code] ?? (openedAt === null ? await whyRefused(workspace) : null);
    if (stop.signal.aborted) return;
    if (why !== null) {
      on.closed(why);
      return;
    }
    timer = setTimeout(connect, backoff(failures));
    failures += 1;
  };

  /** The wait is for a server that is down. A network or a person that is back ends it. */
  const stopWaiting = () => {
    if (timer === undefined) return;
    clearTimeout(timer);
    connect();
  };
  const onVisibility = () => {
    if (document.visibilityState === "visible") stopWaiting();
  };

  function connect(): void {
    let openedAt: number | null = null;
    timer = undefined;
    socket = openSocket(`/api/workspaces/${encodeURIComponent(workspace)}/events`);
    const { signal } = stop;
    socket.addEventListener("open", () => (openedAt = Date.now()), { signal });
    socket.addEventListener(
      "message",
      ({ data }: MessageEvent<unknown>) => dispatch(on, socketEvent(data) ?? { type: "resync" }),
      { signal },
    );
    socket.addEventListener("close", ({ code }) => void ended(code, openedAt), { signal });
  }

  const close = () => {
    stop.abort();
    clearTimeout(timer);
    socket?.close(1000);
    forget();
  };
  const forget = onErase(close);

  window.addEventListener("online", stopWaiting, { signal: stop.signal });
  document.addEventListener("visibilitychange", onVisibility, { signal: stop.signal });
  connect();
  return { close };
}
