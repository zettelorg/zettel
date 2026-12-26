import * as Y from "yjs";

import type { PageSocket, PageSocketHandlers } from "@/api/page-socket";
import type {
  AccessLevel,
  EditRefusal,
  PageId,
  PageServerMessage,
  PresentPerson,
  WorkspaceId,
} from "@/api/types";
import { testId } from "@/test/ids";
import { pause } from "@/test/rest";

import type { ClockRange } from "../../collab/rescue";
import type { Point as Entry, ToBrowser } from "../../fuzz/socket/messages";
import { type Peer, Room } from "../../fuzz/socket/room";
import { seedPage, block } from "../../fuzz/seed";
import { DOC_SCHEMA_VERSION } from "../../schema/nodes";
import { COLLECT_MS } from "../unsettled";
import {
  type ClientFrame,
  decodeClientFrame,
  encodeMessage,
  encodeServerFrame,
  readPresence,
  writePresence,
} from "./server-codec";

/** How a session reaches the server: `openPageSocket`, or this server's stand-in for it. */
export type Connect = (workspace: WorkspaceId, page: PageId, on: PageSocketHandlers) => PageSocket;

export const ana: PresentPerson = { user_id: testId("UserId", 1), name: "Ana", color: 2 };
export const ben: PresentPerson = { user_id: testId("UserId", 2), name: "Ben", color: 3 };

/** A page of two lines, as the server has stored it. */
export const twoLines = (): Uint8Array => seedPage([block("a", "first"), block("b", "second")]);

/** The 24 bytes of a point: the generation, the number of the entry, and who wrote it. */
function writePoint(generation: number, { seq, epoch }: Entry): Uint8Array {
  const point = new Uint8Array(24);
  const view = new DataView(point.buffer);
  view.setUint32(0, generation);
  view.setUint32(4, seq);
  view.setUint32(20, epoch);
  return point;
}

function readPoint(point: Uint8Array): { generation: number; entry: Entry } {
  const view = new DataView(point.buffer, point.byteOffset);
  return {
    generation: view.getUint32(0),
    entry: { seq: view.getUint32(4), epoch: view.getUint32(20) },
  };
}

/** The client id of the reader that this server keeps for itself. */
const WITNESS = 4_000_000_000;

const HISTORY = { known: "none", restored: "restored", cleaned: "unknown" } as const;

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
  private readonly server: FakeServer;
  private readonly on: PageSocketHandlers;

  constructor(server: FakeServer, on: PageSocketHandlers, who: PresentPerson, level: AccessLevel) {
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

export interface FakeServerOptions {
  page?: Uint8Array;
  /** Stores every update a moment after it came. Without it, a test calls `save()`. */
  autosave?: boolean;
}

/**
 * A server for one page that speaks the frames of the real one, around the room that the editor's own
 * simulation uses: nobody hears of a change before it is stored. What it sends arrives a moment later,
 * as from a network, and `quiet()` waits until nothing is on its way.
 */
export class FakeServer {
  readonly sockets: FakeSocket[] = [];
  /** What no honest browser does, and this server saw one do. */
  readonly complaints: string[] = [];
  /** Client ids that belong to somebody else: joining with one is 4409. */
  readonly taken = new Set<number>();
  /** The client id of the next Join turns out to be somebody else's. */
  claimsNext = false;
  autosave: boolean;
  /** Whether a connection gets through at all. */
  isUp = true;
  /** Whether it answers a Join. */
  isAnswering = true;
  schemaVersion: number = DOC_SCHEMA_VERSION;
  private generation = 1;
  private readonly room: Room;
  /** A reader that never writes: it holds what is stored, and nothing else. */
  private witness = new Y.Doc();
  private stored = 0;
  private refusal: { reason: EditRefusal; close: number | null } | null = null;
  private outbox: (() => void)[] = [];
  private draining: Promise<void> | null = null;

  constructor({ page = twoLines(), autosave = true }: FakeServerOptions = {}) {
    this.autosave = autosave;
    this.room = new Room(page);
    this.watch();
  }

  /** Reads the stored page from its start. The room forgets everybody when it crashes. */
  private watch(): void {
    this.witness = new Y.Doc();
    const stateVector = Y.encodeStateVector(this.witness);
    this.room.join({ type: "join", clientId: WITNESS, point: null, stateVector }, (message) =>
      this.witnessed(message),
    );
  }

  /** How a session of `who` connects to this page. */
  as(who: PresentPerson = ana, level: AccessLevel = "edit"): Connect {
    return (_workspace, _page, on) => {
      const socket = new FakeSocket(this, on, who, level);
      this.sockets.push(socket);
      if (this.isUp) socket.opened();
      else socket.drop(1006);
      return socket.browser;
    };
  }

  /** The newest socket. */
  get last(): FakeSocket {
    const socket = this.sockets.at(-1);
    if (socket === undefined) throw new Error("nobody has connected");
    return socket;
  }

  get open(): FakeSocket[] {
    return this.sockets.filter((socket) => socket.isOpen);
  }

  /** How many entries are stored. */
  get entries(): number {
    return this.stored;
  }

  /** The text of the page as it is stored, block by block. */
  text(): string[] {
    const body = this.witness.getXmlFragment("default");
    return body.toArray().map((child) => textIn(child));
  }

  /** Runs `act` a moment later, after everything that was put off before it. */
  later(act: () => void): void {
    this.outbox.push(act);
    this.draining ??= Promise.resolve().then(() => this.drain());
  }

  private drain(): void {
    this.draining = null;
    const acts = this.outbox;
    this.outbox = [];
    for (const act of acts) act();
  }

  /**
   * Resolves when nothing is on its way any more, in either direction. `rest` waits first for what
   * the browser collects before it sends.
   */
  async quiet(rest = true): Promise<void> {
    if (rest) await pause(COLLECT_MS + 10);
    for (let turn = 0; turn < 3; turn += 1) {
      while (this.draining !== null) {
        await this.draining;
        turn = 0;
      }
      await Promise.resolve();
    }
  }

  private witnessed(message: ToBrowser): void {
    if (message.type === "ready") return;
    const updates = message.type === "log" ? message.updates : [message.update];
    for (const update of updates) Y.applyUpdate(this.witness, update);
    this.stored = message.point.seq;
  }

  left(socket: FakeSocket): void {
    if (socket.peer) this.room.leave(socket.peer);
    socket.peer = null;
  }

  /** A frame of a browser arrives. */
  take(socket: FakeSocket, bytes: Uint8Array): void {
    let frame: ClientFrame;
    try {
      frame = decodeClientFrame(bytes);
    } catch {
      this.complaints.push("a frame that cannot be read");
      socket.drop(4400);
      return;
    }
    socket.got.push(frame);
    if ((frame.type === "join") !== (socket.clientId === null)) {
      this.complaints.push(
        `${frame.type} ${socket.clientId === null ? "before" : "after"} the Join`,
      );
      socket.drop(4400);
      return;
    }
    this.handle(socket, frame);
  }

  private handle(socket: FakeSocket, frame: ClientFrame): void {
    switch (frame.type) {
      case "join":
        this.join(socket, frame);
        break;
      case "rescue":
        socket.rescue = frame.clocks;
        break;
      case "update":
        this.update(socket, frame.update);
        break;
      case "awareness":
        this.presence(socket, frame.update);
        break;
    }
  }

  private join(socket: FakeSocket, join: Extract<ClientFrame, { type: "join" }>): void {
    socket.clientId = join.clientId;
    if (!this.isAnswering) return;
    if (join.schemaVersion !== this.schemaVersion) return socket.drop(4426);
    const point = join.point === null ? null : readPoint(join.point);
    if (point !== null && point.generation !== this.generation) return socket.drop(4412);
    if (this.claimsNext) this.taken.add(join.clientId);
    this.claimsNext = false;
    if (this.taken.has(join.clientId)) return socket.drop(4409);
    socket.peer = this.room.join(
      {
        type: "join",
        clientId: join.clientId,
        point: point?.entry ?? null,
        stateVector: join.stateVector,
      },
      (message) => this.send(socket, message),
    );
  }

  private send(socket: FakeSocket, message: ToBrowser): void {
    if (message.type === "ready") {
      socket.tell({ type: "ready", level: socket.level });
      this.introduce(socket);
      return;
    }
    const point = writePoint(this.generation, message.point);
    socket.point = point;
    socket.say(
      message.type === "log"
        ? encodeServerFrame({ ...message, point })
        : encodeServerFrame({ ...message, point, history: HISTORY[message.history] }),
    );
  }

  /** An empty Log to everybody, which is how the server shows that it is there. */
  ping(): void {
    for (const socket of this.open) {
      if (socket.point === null) continue;
      socket.say(encodeServerFrame({ type: "log", point: socket.point, received: 0, updates: [] }));
    }
  }

  private update(socket: FakeSocket, update: Uint8Array): void {
    if (socket.peer === null || socket.isFrozen) return;
    socket.updates += 1;
    const rescue = socket.rescue;
    socket.rescue = [];
    const refusal = this.refusal ?? this.refusalFor(socket);
    this.refusal = null;
    if (refusal !== null) return this.refuse(socket, refusal);
    let taken = false;
    try {
      taken = this.room.receive(socket.peer, update, rescue);
    } catch (error) {
      this.complaints.push(String(error));
    }
    if (!taken) {
      this.complaints.push("an update that is not its sender's own");
      return this.refuse(socket, { reason: "invalid", close: 4400 });
    }
    if (this.autosave) this.later(() => this.save());
  }

  private refusalFor(socket: FakeSocket): { reason: EditRefusal; close: number | null } | null {
    const mayEdit = socket.level === "edit" || socket.level === "full";
    return mayEdit ? null : { reason: "not_allowed", close: null };
  }

  private refuse(
    socket: FakeSocket,
    { reason, close }: { reason: EditRefusal; close: number | null },
  ): void {
    socket.isFrozen = true;
    socket.tell({ type: "refused", first: socket.updates, reason });
    if (close !== null) socket.drop(close);
  }

  /** The next update that arrives is refused, and its socket closed if `close` says so. */
  refuseNext(reason: EditRefusal, close: number | null = null): void {
    this.refusal = { reason, close };
  }

  /** Passes on where somebody is, with who they are, as the server writes it. */
  private presence(socket: FakeSocket, update: Uint8Array): void {
    const own = readPresence(update).filter(({ client }) => client === socket.clientId);
    const states = own.map((entry) => {
      const state: unknown = JSON.parse(entry.state);
      if (typeof state !== "object" || state === null) return entry;
      const cursor: unknown = "cursor" in state ? state.cursor : null;
      return { ...entry, state: JSON.stringify({ cursor, user: socket.who }) };
    });
    if (states.length === 0) return;
    socket.where = encodeServerFrame({ type: "awareness", update: writePresence(states) });
    for (const other of this.open) if (other !== socket && other.peer) other.say(socket.where);
  }

  /** Whoever comes later hears where everybody is. */
  private introduce(socket: FakeSocket): void {
    for (const other of this.open) if (other !== socket && other.where) socket.say(other.where);
  }

  /** Stores everything. Afterwards, and only then, everybody hears of it. */
  save(): void {
    this.room.save();
  }

  /** Says the same to everybody who is connected. */
  tell(message: PageServerMessage): void {
    for (const socket of this.open) socket.tell(message);
  }

  /** What somebody may do changes, and they are told. */
  setLevel(level: AccessLevel, who: PresentPerson = ana): void {
    for (const socket of this.open) {
      if (socket.who.user_id !== who.user_id) continue;
      socket.level = level;
      socket.tell({ type: "level", level });
    }
  }

  /** Closes every socket with `code`. */
  closeAll(code: number): void {
    for (const socket of this.open) socket.drop(code);
  }

  /** The server dies and starts again: only what is stored is left, and nobody is connected. */
  crash(): void {
    this.closeAll(1006);
    this.room.crash();
    this.watch();
  }

  /** The database is replaced by a backup from when only the first `entries` were stored. */
  restoreBackup(entries: number): void {
    this.closeAll(1006);
    this.room.restoreBackup(entries);
    this.watch();
  }

  /** The old entries of the log are cleaned away. */
  clean(): void {
    this.room.clean();
  }

  /** The page starts over with a new document. */
  startOver(): void {
    this.generation += 1;
    this.closeAll(4412);
  }
}

function textIn(node: Y.XmlElement | Y.XmlText | Y.XmlHook): string {
  if (node instanceof Y.XmlText) return node.toString().replace(/<[^>]+>/g, "");
  if (node instanceof Y.XmlElement) return node.toArray().map(textIn).join("");
  return "";
}
