import { openSocket } from "./client";
import type { PageId, WorkspaceId } from "./types";

/** What the socket of a page tells its owner. Nothing of it is called after `close()`. */
export interface PageSocketHandlers {
  opened(): void;
  /** One message of the server. A text message, which it never sends, comes as no bytes at all. */
  frame(bytes: Uint8Array): void;
  /** The server or the network ended it, with this close code. */
  closed(code: number): void;
}

/** The bytes of one message, in a buffer of their own. */
export type Frame = Uint8Array<ArrayBuffer>;

export interface PageSocket {
  /** Sends one frame. One that is sent before the socket is open is dropped. */
  send(frame: Frame): void;
  close(): void;
}

/** A socket is open when its `readyState` is this, in every browser. */
const OPEN = 1;

/**
 * The WebSocket of a page's text, and nothing else: what the frames mean, when to join and when to
 * come back is decided by the editor's session.
 */
export function openPageSocket(
  workspace: WorkspaceId,
  page: PageId,
  on: PageSocketHandlers,
): PageSocket {
  const path = `/api/workspaces/${encodeURIComponent(workspace)}/pages/${encodeURIComponent(page)}`;
  const socket = openSocket(`${path}/socket`);
  socket.binaryType = "arraybuffer";
  const stop = new AbortController();
  const { signal } = stop;
  socket.addEventListener("open", () => on.opened(), { signal });
  socket.addEventListener(
    "message",
    ({ data }: MessageEvent<unknown>) =>
      on.frame(data instanceof ArrayBuffer ? new Uint8Array(data) : new Uint8Array()),
    { signal },
  );
  socket.addEventListener("close", ({ code }) => on.closed(code), { signal });
  return {
    send: (frame) => {
      if (socket.readyState === OPEN) socket.send(frame);
    },
    close: () => {
      stop.abort();
      socket.close(1000);
    },
  };
}
