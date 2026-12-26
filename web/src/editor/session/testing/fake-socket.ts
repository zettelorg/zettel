import type { PageSocket, PageSocketHandlers } from "@/api/page-socket";
import type { AccessLevel, PageServerMessage, PresentPerson } from "@/api/types";

import type { ClockRange } from "../../collab/rescue";
import type { Peer } from "../../fuzz/socket/room";
import { type ClientFrame, encodeMessage, readPresence } from "./server-codec";

/** What a socket needs of the server it belongs to. */
export interface SocketHost {
  /** Runs `act` a moment later, after everything that was put off before it. */
  later(act: () => void): void;
  left(socket: FakeSocket): void;
  /** A frame of the browser arrives. */
  take(socket: FakeSocket, bytes: Uint8Array): void;
}

/** One socket, as the server of the tests sees it. */
export class FakeSocket {
  /** Every frame the browser sent on it, oldest first. */
  readonly got: ClientFrame[] = [];
  readonly who: PresentPerson;
  level: AccessLevel;
  peer: Peer | null = null;
  clientId: number | null = null;
  /** The last stored state it was told of. */
  point: Uint8Array | null = null;
  /** The last thing it said about where it is, as the others got it. */
  where: Uint8Array | null = null;
  /** Named by the browser for its next update. */
  rescue: ClockRange[] = [];
  /** How many updates it sent. */
  updates = 0;
  /** It takes no update any more. */
  isFrozen = false;
  /** The code the server closed it with, `"browser"` when the browser did, `null` while it is open. */
  ended: number | "browser" | null = null;
  private readonly server: SocketHost;
  private readonly on: PageSocketHandlers;

  constructor(server: SocketHost, on: PageSocketHandlers, who: PresentPerson, level: AccessLevel) {
    this.server = server;
    this.on = on;
    this.who = who;
    this.level = level;
  }

  get isOpen(): boolean {
    return this.ended === null;
  }

  get joins() {
    return this.got.flatMap((frame) => (frame.type === "join" ? [frame] : []));
  }

  /** The updates the browser sent on it, as bytes. */
  get sentUpdates(): Uint8Array[] {
    return this.got.flatMap((frame) => (frame.type === "update" ? [frame.update] : []));
  }

  /** What the browser sent, by kind, without where its caret was. */
  get kinds(): ClientFrame["type"][] {
    return this.got.map(({ type }) => type).filter((type) => type !== "awareness");
  }

  /** The states the browser sent of itself, as JSON, oldest first. */
  get presences(): string[] {
    return this.got.flatMap((frame) =>
      frame.type === "awareness" ? readPresence(frame.update).map(({ state }) => state) : [],
    );
  }

  /** The server sends bytes, which arrive a moment later, in the order they were sent. */
  say(frame: Uint8Array): void {
    this.server.later(() => {
      if (this.isOpen) this.on.frame(frame);
    });
  }

  tell(message: PageServerMessage): void {
    this.say(encodeMessage(message));
  }

  /** The server, or the network, ends the socket. */
  drop(code: number): void {
    this.server.later(() => {
      if (!this.isOpen) return;
      this.ended = code;
      this.server.left(this);
      this.on.closed(code);
    });
  }

  opened(): void {
    this.server.later(() => {
      if (this.isOpen) this.on.opened();
    });
  }

  /** What the browser holds of it. */
  readonly browser: PageSocket = {
    send: (frame) => {
      if (this.isOpen) this.server.take(this, frame);
    },
    close: () => {
      if (!this.isOpen) return;
      this.ended = "browser";
      this.server.left(this);
    },
  };
}
