import * as Y from "yjs";

import type { Frame } from "@/api/page-socket";
import type { AccessLevel } from "@/api/types";

import { createBody, openBody, type PageBody as BodyParts } from "../collab/body";
import type { ClockRange } from "../collab/rescue";
import { DOC_SCHEMA_VERSION } from "../schema/nodes";
import { encodeJoin, type History, type Point } from "./codec";
import { Presence } from "./presence";

/** Marks what came from the network: it is not this page view's change, and is never sent. */
export const FROM_SERVER = { name: "server" };

const WRITES = { view: false, comment: false, edit: true, full: true } as const satisfies Record<
  AccessLevel,
  boolean
>;

/** Whether the server lets this person change the page. Nobody may before it has said so. */
export const mayWrite = (level: AccessLevel | null): boolean => level !== null && WRITES[level];

/** The first frame of a socket: what this document has, and the last stored state it has all of. */
export const joinOf = (doc: Y.Doc, point: Point | null): Frame =>
  encodeJoin({
    schemaVersion: DOC_SCHEMA_VERSION,
    clientId: doc.clientID,
    point,
    stateVector: Y.encodeStateVector(doc),
  });

/** The document of a page view, and everything that is bound to it. */
export interface Body extends BodyParts {
  doc: Y.Doc;
  presence: Presence;
}

/** What a document tells whoever owns it. */
export interface BodyEvents {
  /** A change that this page view made itself, repairs of the guard included. */
  edited: (update: Uint8Array) => void;
  /** The guard has put back text of this page view. The change that follows brings it. */
  putBack: (clocks: ClockRange[]) => void;
  /** Where this page view is, to be told to the others. */
  presence: (update: Uint8Array) => void;
  /** Who else is on the page has changed. */
  changed: () => void;
}

/** An empty document under another client id than `former`, with its guard, gate and presence. */
export function makeBody(former: Y.Doc | null, on: BodyEvents): Body {
  const doc = createBody(former);
  const parts = openBody(doc);
  const presence = new Presence(doc, on.presence, on.changed);
  doc.on("update", (update: Uint8Array, _origin: unknown, _doc: Y.Doc, tr: Y.Transaction) => {
    // What others wrote is theirs to send. Only the server may pass it on, once it is stored.
    if (tr.local) on.edited(update);
  });
  parts.guard.onPutBack((putBack) => on.putBack(putBack.flatMap(({ clocks }) => clocks)));
  return { ...parts, doc, presence };
}

export function destroyBody({ doc, presence, gate }: Body): void {
  // What waits for the end of a word runs now, and finds its socket gone.
  gate.close();
  presence.destroy();
  doc.destroy();
}

/**
 * Applies what the server has stored, in one transaction. For somebody who may edit it goes through
 * the guard, which puts back what others deleted without having seen it. For a reader it does not:
 * a repair is an edit, and a reader may make none.
 */
export function applyStored(
  { doc, guard }: Body,
  updates: readonly Uint8Array[],
  writes: boolean,
): void {
  if (updates.length === 0) return;
  if (writes) {
    guard.applyBatch(updates, FROM_SERVER);
    return;
  }
  const all = () => updates.forEach((update) => Y.applyUpdate(doc, update, FROM_SERVER));
  Y.transact(doc, all, FROM_SERVER, false);
}

/** What a server says about itself when it sends a whole document. */
export interface Told {
  history: History;
  /** Of the server. */
  stateVector: Uint8Array;
}

/**
 * Whether the server was put back to an older state under this document. It says so when it knows.
 * When it cannot tell, the clocks do: the document then holds more of somebody than the server, or
 * more of its own than what it still has to send, which begins at `unsentFrom`. `own`: whether its
 * own content counts at all. What a reader's editor wrote by itself was never the server's to lose.
 */
export function isRestored(
  doc: Y.Doc,
  { history, stateVector }: Told,
  unsentFrom: number | null,
  own: boolean,
): boolean {
  if (history !== "unknown") return history === "restored";
  const stored = Y.decodeStateVector(stateVector);
  const here = Y.decodeStateVector(Y.encodeStateVector(doc));
  if (unsentFrom !== null) here.set(doc.clientID, unsentFrom);
  if (!own) here.delete(doc.clientID);
  return [...here].some(([client, clock]) => clock > (stored.get(client) ?? 0));
}
