import type { PageServerMessage } from "@/api/types";

import type { ClockRange } from "../../collab/rescue";
import type { Point as Entry } from "../../fuzz/socket/messages";
import {
  frame,
  HISTORIES,
  KIND,
  Reader,
  Unreadable,
  UPDATE,
  varuint,
  withLength,
  type Join,
  type ServerFrame,
} from "../codec";

/** The server's half of the codec, for whoever plays the server in a test. */

export type ClientFrame =
  | ({ type: "join" } & Join)
  | { type: "update"; update: Uint8Array }
  | { type: "awareness"; update: Uint8Array }
  | { type: "rescue"; clocks: ClockRange[] };

function readJoin(reader: Reader): ClientFrame {
  const schemaVersion = reader.varuint();
  const clientId = reader.varuint();
  const point = reader.bytes();
  const stateVector = reader.bytes();
  reader.end();
  return {
    type: "join",
    schemaVersion,
    clientId,
    point: point.length === 0 ? null : point,
    stateVector,
  };
}

function readRescue(reader: Reader): ClientFrame {
  const clocks: ClockRange[] = [];
  while (!reader.isDone) clocks.push([reader.varuint(), reader.varuint()]);
  return { type: "rescue", clocks };
}

function readSync(reader: Reader): ClientFrame {
  if (reader.varuint() !== UPDATE) throw new Unreadable("a sync step");
  const update = reader.bytes();
  reader.end();
  return { type: "update", update };
}

/** Reads a frame of a browser, or throws what the server would close with 4400 for. */
export function decodeClientFrame(bytes: Uint8Array): ClientFrame {
  const reader = new Reader(bytes);
  switch (reader.varuint()) {
    case KIND.join:
      return readJoin(reader);
    case KIND.sync:
      return readSync(reader);
    case KIND.rescue:
      return readRescue(reader);
    case KIND.awareness: {
      const update = reader.bytes();
      reader.end();
      return { type: "awareness", update };
    }
    default:
      throw new Unreadable("an unknown type");
  }
}

export const encodeMessage = (message: PageServerMessage): Uint8Array =>
  frame([KIND.message], new TextEncoder().encode(JSON.stringify(message)));

export function encodeServerFrame(sent: Exclude<ServerFrame, { type: "unreadable" }>): Uint8Array {
  switch (sent.type) {
    case "log":
      return frame(
        [KIND.log],
        withLength(sent.point),
        varuint(sent.received),
        ...sent.updates.map(withLength),
      );
    case "document":
      return frame(
        [KIND.document, ...varuint(HISTORIES.indexOf(sent.history))],
        withLength(sent.point),
        withLength(sent.stateVector),
        withLength(sent.update),
      );
    case "message":
      return encodeMessage(sent.message);
    case "awareness":
      return frame([KIND.awareness], withLength(sent.update));
  }
}

/** One entry of an awareness update: whose it is, how often it changed, and the state as JSON. */
export interface Presence {
  client: number;
  clock: number;
  state: string;
}

export function readPresence(update: Uint8Array): Presence[] {
  const reader = new Reader(update);
  return Array.from({ length: reader.varuint() }, () => ({
    client: reader.varuint(),
    clock: reader.varuint(),
    state: new TextDecoder().decode(reader.bytes()),
  }));
}

export const writePresence = (entries: readonly Presence[]): Uint8Array =>
  frame(
    varuint(entries.length),
    ...entries.flatMap(({ client, clock, state }) => [
      [...varuint(client), ...varuint(clock)],
      withLength(new TextEncoder().encode(state)),
    ]),
  );

/** The 24 bytes of a point: the generation, the number of the entry, and who wrote it. */
export function writePoint(generation: number, { seq, epoch }: Entry): Uint8Array {
  const point = new Uint8Array(24);
  const view = new DataView(point.buffer);
  view.setUint32(0, generation);
  view.setUint32(4, seq);
  view.setUint32(20, epoch);
  return point;
}

export function readPoint(point: Uint8Array): { generation: number; entry: Entry } {
  const view = new DataView(point.buffer, point.byteOffset);
  return {
    generation: view.getUint32(0),
    entry: { seq: view.getUint32(4), epoch: view.getUint32(20) },
  };
}
