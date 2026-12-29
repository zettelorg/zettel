import { backoff, onWake, wasGood } from "@/lib/backoff";
import { elapsed } from "@/lib/elapsed";
import { onErase } from "@/lib/erasers";
import { countSignIn, signInCount } from "@/lib/session-end";

import { handEvent, socketEvent } from "./boundary";
import { openSocket } from "./client";
import { request } from "./request";
import { type Refusal, whyRefused } from "./why-refused";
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

/** What became of a workspace whose socket was refused. `null` means: try again. */
const ENDS = {
  there: null,
  unknown: null,
  damaged: null,
  signed_out: "signed_out",
  missing: "removed",
} as const satisfies Record<Refusal, EventsEnd | null>;

const refusedWhy = async (workspace: WorkspaceId): Promise<EventsEnd | null> =>
  ENDS[
    await whyRefused(() =>
      request("GET /api/workspaces/{workspace_id}", { path: { workspace_id: workspace } }),
    )
  ];

/** How to open the sockets again that ended with their session. */
const waitingForSignIn = new Set<() => void>();
/** The same person has a session again, so every socket that ended for want of one goes on. */
export function resumeWorkspaceEvents(): void {
  countSignIn();
  const waiting = [...waitingForSignIn];
  waitingForSignIn.clear();
  for (const connect of waiting) connect();
}

/**
 * Connects once the person has signed in again, and `true` until then. If they have since the
 * socket was opened, it ended with the session before that, and the new one is tried at once.
 */
function waitForSignIn(connect: () => void, signInsBefore: number): boolean {
  if (signInCount() === signInsBefore) {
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
    const why = endings[code] ?? (openedAt === null ? await refusedWhy(workspace) : null);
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
    const signInsBefore = signInCount();
    timer = undefined;
    socket = openSocket(`/api/workspaces/${encodeURIComponent(workspace)}/events`);
    const { signal } = stop;
    socket.addEventListener("open", () => (openedAt = elapsed()), { signal });
    socket.addEventListener(
      "message",
      ({ data }: MessageEvent<unknown>) => handEvent(on, socketEvent(data) ?? { type: "resync" }),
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
