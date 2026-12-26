import { pageServerMessage } from "@/api/boundary";
import type { Frame } from "@/api/page-socket";
import type { PageServerMessage } from "@/api/types";

import type { ClockRange } from "../collab/rescue";

/**
 * The frames of a page's socket. Each is one binary message: a type, then numbers as lib0 writes them
 * (seven bits a byte, the low ones first) and bytes with their length in front. The server's tests
 * and these read the same list of examples.
 */

/**
 * One stored state of a page's text, as the server names it. The browser keeps the last one and hands
 * it back when it joins again. It does not look inside.
 */
export type Point = Uint8Array;

const POINT_BYTES = 24;
const U32 = 0xffff_ffff;

/** The first byte of every frame. */
export const KIND = {
  sync: 0x00,
  awareness: 0x01,
  log: 0x64,
  message: 0x65,
  join: 0x66,
  document: 0x67,
  rescue: 0x68,
} as const;
/** The only step of the sync protocol that this socket has. */
export const UPDATE = 0x02;

export interface Join {
  schemaVersion: number;
  /** The id this page view writes under. */
  clientId: number;
  /** The last state this browser has all of, or `null` when it has nothing. */
  point: Point | null;
  stateVector: Uint8Array;
}

/**
 * What became of the point a browser came back with: nothing to say, the server was put back to an
 * older state for certain, or the server cannot tell any more.
 */
export type History = "none" | "restored" | "unknown";

export const HISTORIES: readonly History[] = ["none", "restored", "unknown"];

export type ServerFrame =
  | {
      type: "log";
      /** Everything up to here is stored, and is in this frame or was sent before. */
      point: Point;
      /** How many updates of this socket are stored. */
      received: number;
      /** Stored entries, each byte for byte as its author sent it. */
      updates: Uint8Array[];
    }
  | {
      type: "document";
      history: History;
      point: Point;
      /** Of the server. */
      stateVector: Uint8Array;
      /** Everything the browser lacks, as one difference. */
      update: Uint8Array;
    }
  | { type: "message"; message: PageServerMessage }
  | { type: "awareness"; update: Uint8Array }
  /** A message of a kind this build does not know can be passed over. A broken frame cannot. */
  | { type: "unreadable"; of: "message" | "frame" };

/** A frame with stored changes of the page: entries of its log, or all that a browser lacks. */
export type CatchUp = Extract<ServerFrame, { type: "log" | "document" }>;

/** The changes in such frames, in the order they are to be applied. */
export const updatesIn = (frames: readonly CatchUp[]): Uint8Array[] =>
  frames.flatMap((frame) => (frame.type === "log" ? frame.updates : [frame.update]));

export function varuint(value: number): number[] {
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new RangeError(`${value} is not a number a frame can hold`);
  }
  const bytes: number[] = [];
  let rest = value;
  while (rest > 0x7f) {
    bytes.push((rest % 0x80) + 0x80);
    rest = Math.floor(rest / 0x80);
  }
  bytes.push(rest);
  return bytes;
}

export const withLength = (bytes: Uint8Array): number[] => [...varuint(bytes.length), ...bytes];

/** Sizes the frame once, so that a large update is copied once. */
export function frame(...parts: (readonly number[] | Uint8Array)[]): Frame {
  const whole = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let at = 0;
  for (const part of parts) {
    whole.set(part, at);
    at += part.length;
  }
  return whole;
}

/** The first frame of a socket, and the only one before the server says `ready`. */
export function encodeJoin({ schemaVersion, clientId, point, stateVector }: Join): Frame {
  return frame(
    [KIND.join, ...varuint(schemaVersion), ...varuint(clientId)],
    varuint(point?.length ?? 0),
    point ?? [],
    varuint(stateVector.length),
    stateVector,
  );
}

/** One update, exactly as the editor made it. */
export const encodeUpdate = (update: Uint8Array): Frame =>
  frame([KIND.sync, UPDATE, ...varuint(update.length)], update);

/** Presence, as y-protocols writes it. */
export const encodeAwareness = (update: Uint8Array): Frame =>
  frame([KIND.awareness], withLength(update));

/** One entry of an awareness update: whose it is, how often it changed, and the state as JSON. */
export interface PresenceEntry {
  client: number;
  clock: number;
  state: string;
}

/** The inside of a presence frame, in the format of y-protocols. */
export const writePresence = (entries: readonly PresenceEntry[]): Uint8Array =>
  frame(
    varuint(entries.length),
    ...entries.flatMap(({ client, clock, state }) => [
      [...varuint(client), ...varuint(clock)],
      withLength(new TextEncoder().encode(state)),
    ]),
  );

/** "The next update puts back these characters of mine", by the clocks they were first typed with. */
export const encodeRescue = (clocks: readonly ClockRange[]): Frame =>
  frame([
    KIND.rescue,
    ...clocks.flatMap(([clock, length]) => [...varuint(clock), ...varuint(length)]),
  ]);

export class Unreadable extends Error {}

export class Reader {
  private at = 0;
  private readonly from: Uint8Array;

  constructor(from: Uint8Array) {
    this.from = from;
  }

  get isDone(): boolean {
    return this.at >= this.from.length;
  }

  varuint(): number {
    let value = 0;
    for (let scale = 1; ; scale *= 0x80) {
      const byte = this.from[this.at++];
      if (byte === undefined) throw new Unreadable("a number is cut off");
      value += (byte % 0x80) * scale;
      if (!Number.isSafeInteger(value)) throw new Unreadable("a number is too large");
      if (byte < 0x80) return value;
    }
  }

  /** A copy: the frame may be the buffer of the socket, and what is read here is kept. */
  bytes(): Uint8Array {
    const length = this.varuint();
    const end = this.at + length;
    if (end > this.from.length) throw new Unreadable("bytes are cut off");
    const bytes = this.from.slice(this.at, end);
    this.at = end;
    return bytes;
  }

  rest(): Uint8Array {
    const bytes = this.from.slice(this.at);
    this.at = this.from.length;
    return bytes;
  }

  point(): Point {
    const point = this.bytes();
    if (point.length !== POINT_BYTES) throw new Unreadable("a point has 24 bytes");
    return point;
  }

  end(): void {
    if (!this.isDone) throw new Unreadable("the frame goes on");
  }
}

function readLog(reader: Reader): ServerFrame {
  const point = reader.point();
  const received = reader.varuint();
  if (received > U32) throw new Unreadable("more updates than a socket counts");
  const updates: Uint8Array[] = [];
  while (!reader.isDone) updates.push(reader.bytes());
  return { type: "log", point, received, updates };
}

function readDocument(reader: Reader): ServerFrame {
  const history = HISTORIES[reader.varuint()];
  if (history === undefined) throw new Unreadable("an unknown history");
  const point = reader.point();
  const stateVector = reader.bytes();
  const update = reader.bytes();
  reader.end();
  return { type: "document", history, point, stateVector, update };
}

function readMessage(reader: Reader): ServerFrame {
  const text = new TextDecoder().decode(reader.rest());
  const message = pageServerMessage(text);
  return message === null ? { type: "unreadable", of: "message" } : { type: "message", message };
}

function readAwareness(reader: Reader): ServerFrame {
  const update = reader.bytes();
  reader.end();
  return { type: "awareness", update };
}

function read(reader: Reader): ServerFrame {
  switch (reader.varuint()) {
    case KIND.log:
      return readLog(reader);
    case KIND.document:
      return readDocument(reader);
    case KIND.message:
      return readMessage(reader);
    case KIND.awareness:
      return readAwareness(reader);
    default:
      throw new Unreadable("an unknown type");
  }
}

/** Reads a frame of the server. It never throws: what cannot be read is said by the result. */
export function decodeServerFrame(bytes: Uint8Array): ServerFrame {
  try {
    return read(new Reader(bytes));
  } catch (error) {
    if (error instanceof Unreadable) return { type: "unreadable", of: "frame" };
    throw error;
  }
}

/** Who takes what a frame of the server says. */
export interface Hearing {
  catchUp: (frame: CatchUp) => void;
  told: (message: PageServerMessage) => void;
  presence: (update: Uint8Array) => void;
  /** The frame cannot be read. It may have held anything. */
  broken: () => void;
}

/**
 * Reads a frame of the server and hands it to whoever it is for. A message of a kind this build
 * does not know says nothing it needs, and is passed over. A broken frame is not.
 */
export function hear(bytes: Uint8Array, on: Hearing): void {
  const frame = decodeServerFrame(bytes);
  switch (frame.type) {
    case "log":
    case "document":
      on.catchUp(frame);
      break;
    case "message":
      on.told(frame.message);
      break;
    case "awareness":
      on.presence(frame.update);
      break;
    case "unreadable":
      if (frame.of === "frame") on.broken();
      break;
  }
}
