import type { Command } from "@tiptap/pm/state";
import * as Y from "yjs";

import { bodyOf } from "../collab/body";
import { setAttributes } from "../collab/inlinePieces";
import { onLocalUpdate, type } from "./client";
import { openClient, runAt } from "./pair";
import { block, seedPage } from "./seed";

export const threeLines = [block("x", "one"), block("y", "two"), block("z", "three")];

/** What A does while B types "!" at the end of the first block, as A's updates one by one. */
export function typistAndMover(...commands: Command[]) {
  const page = seedPage(threeLines);
  const mover = openClient(page, { index: 0, clientId: 100 });
  const typist = openClient(page, { index: 1, clientId: 200 });
  const moves: Uint8Array[] = [];
  onLocalUpdate(mover, (bytes) => moves.push(bytes));
  for (const command of commands) runAt(mover, 1, 0, command);
  const mine: Uint8Array[] = [];
  onLocalUpdate(typist, (bytes) => mine.push(bytes));
  type(typist, 0, 3, "!");
  return { mover, typist, moves, mine };
}

/** A plain block that somebody adds in front of the last one: the server, when it puts text back. */
export function blockBy(clientId: number, id: string, text: string): Uint8Array[] {
  const doc = new Y.Doc();
  Y.applyUpdate(doc, seedPage(threeLines));
  doc.clientID = clientId;
  const changes: Uint8Array[] = [];
  doc.on("update", (bytes: Uint8Array) => changes.push(bytes));
  const added = new Y.XmlElement("textBlock");
  bodyOf(doc).insert(2, [added]);
  setAttributes(added, { id, kind: "paragraph", indent: 0 });
  added.insert(0, [new Y.XmlText(text)]);
  return changes;
}
