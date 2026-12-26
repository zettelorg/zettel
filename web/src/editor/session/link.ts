import type { Frame, PageSocket, PageSocketHandlers } from "@/api/page-socket";
import { wasGood } from "@/lib/backoff";
import { elapsed } from "@/lib/elapsed";
import { PATIENCE } from "@/lib/patience";
import { signInCount } from "@/lib/session-end";

import type { CompositionGate } from "../collab/composition";

/** The server says something at least every 20 s. After this long without a word, it is gone. */
export const SILENCE_MS = 45_000;
/** How often the server says something at least. Quiet for longer, a socket is to be doubted. */
export const KEEP_ALIVE_MS = 20_000;
/** How long a socket that is doubted has to say something. */
export const DOUBT_MS = 3000;

export interface LinkHost {
  connect: (on: PageSocketHandlers) => PageSocket;
  /** The gate of the document that is open: what the server says waits there for the end of a word. */
  gate: () => CompositionGate;
  opened: () => void;
  frame: (bytes: Uint8Array) => void;
  /** `held`: the connection was a good one. */
  closed: (code: number, held: boolean) => void;
  /** The server said nothing for too long, or the socket did not open in the time a request gets. */
  silent: () => void;
}

/**
 * The socket that is open, if one is. Whatever a socket says reaches its owner at the gate, in the
 * order it came, and only while it is the open one: nothing a former socket said, or says late, is
 * taken for the word of the one that replaced it.
 */
export class Link {
  private readonly host: LinkHost;
  private socket: PageSocket | null = null;
  /** Counts the sockets. */
  private connection = 0;
  private joinedAt: number | null = null;
  /** When the server last said anything on the open socket. */
  private heardAt = 0;
  /** How often somebody had signed in again when the open socket was opened. */
  signIns = 0;
  private silenceTimer: ReturnType<typeof setTimeout> | undefined;
  private isEnded = false;

  constructor(host: LinkHost) {
    this.host = host;
  }

  open(): void {
    this.connection += 1;
    const mine = this.connection;
    const heard = (act: () => void) => {
      this.host.gate().whenIdle(() => {
        if (mine === this.connection && !this.isEnded) act();
      });
    };
    this.joinedAt = null;
    this.signIns = signInCount();
    this.heardAt = elapsed();
    // A network that swallows everything leaves a socket opening for minutes, long after it is back.
    this.listen(PATIENCE);
    this.socket = this.host.connect({
      opened: () => heard(() => this.host.opened()),
      frame: (bytes) =>
        heard(() => {
          this.heardAt = elapsed();
          this.listen();
          this.host.frame(bytes);
        }),
      closed: (code) =>
        heard(() => {
          const held = wasGood(this.joinedAt);
          this.forget();
          this.host.closed(code, held);
        }),
    });
  }

  /** The Join goes out: from now on the server has to say something every so often. */
  joined(): void {
    this.joinedAt = elapsed();
    this.listen();
  }

  send(frame: Frame): void {
    this.socket?.send(frame);
  }

  /** How long the server has said nothing on the open socket. */
  get quietFor(): number {
    return elapsed() - this.heardAt;
  }

  /**
   * There is reason to doubt the socket: the computer slept, or the network is another one. If
   * something waits to be saved, or the server is overdue, it has a moment to say anything at all,
   * and counts as dead if it does not.
   */
  doubt(hasUnsent: boolean): void {
    if (this.socket === null) return;
    if (hasUnsent || this.quietFor > KEEP_ALIVE_MS) this.listen(DOUBT_MS);
  }

  /** Closes the socket. Nothing it still says is heard. */
  close(): void {
    this.socket?.close();
    this.forget();
  }

  /** Closes the socket for good: no other one is opened after it. */
  end(): void {
    this.isEnded = true;
    this.close();
  }

  private forget(): void {
    this.socket = null;
    this.connection += 1;
    clearTimeout(this.silenceTimer);
  }

  /** Starts the wait for the server's next word anew. */
  private listen(patience = SILENCE_MS): void {
    clearTimeout(this.silenceTimer);
    this.silenceTimer = setTimeout(() => this.host.silent(), patience);
  }
}
