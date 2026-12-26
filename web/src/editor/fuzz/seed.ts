import { getSchema, type JSONContent } from "@tiptap/core";
import { prosemirrorJSONToYDoc } from "@tiptap/y-tiptap";
import * as Y from "yjs";

import { BODY_FIELD, bodyOf } from "../collab/body";
import { fillTextSlots } from "../collab/textSlots";
import { schemaExtensions } from "../schema/nodes";

export interface SeedBlock {
  id: string;
  text: string;
  indent: number;
  /** The text becomes the cells of a table with two columns. */
  table?: boolean;
}

export const block = (id: string, text: string, indent = 0): SeedBlock => ({ id, text, indent });

const textNodes = (text: string): JSONContent[] => (text === "" ? [] : [{ type: "text", text }]);

const cell = (text: string): JSONContent => ({ type: "tableCell", content: textNodes(text) });

function toNode({ id, text, indent, table }: SeedBlock): JSONContent {
  const attrs = { id, indent };
  if (!table) return { type: "textBlock", attrs, content: textNodes(text) };
  const chars = Array.from(text);
  const content = Array.from({ length: Math.ceil(chars.length / 2) }, (_, row) => ({
    type: "tableRow",
    content: [cell(chars[row * 2] ?? ""), cell(chars[row * 2 + 1] ?? "")],
  }));
  return { type: "table", attrs, content };
}

export const SEED_CLIENT = 1;

/** A stored page. Its client id is fixed, because Yjs orders conflicting changes by it. */
export function storedPage(content: JSONContent[]): Uint8Array {
  const made = prosemirrorJSONToYDoc(
    getSchema(schemaExtensions),
    { type: "doc", content },
    BODY_FIELD,
  );
  const doc = new Y.Doc();
  doc.clientID = SEED_CLIENT;
  const blocks = bodyOf(made).toArray();
  bodyOf(doc).insert(
    0,
    blocks.filter((child) => child instanceof Y.XmlElement).map((child) => child.clone()),
  );
  fillTextSlots(bodyOf(doc));
  return Y.encodeStateAsUpdate(doc);
}

export const seedPage = (blocks: readonly SeedBlock[]): Uint8Array =>
  storedPage(blocks.map(toNode));
