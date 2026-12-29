import { Node, type AnyExtension } from "@tiptap/core";

import { CodeBlock } from "./codeBlock";
import { inlineNodes } from "./inline";
import { leafBlocks } from "./leafBlocks";
import { marks } from "./marks";
import { tableNodes } from "./table";
import { TextBlock } from "./textBlock";

/** Raised when a client that does not know the change could damage a page. */
export const DOC_SCHEMA_VERSION = 4;

/** A flat list. See `KeepOneBlock` for why it may be empty. */
const Page = Node.create({ name: "doc", topNode: true, content: "block*" });

const Text = Node.create({ name: "text", group: "inline" });

/** Everything a page can hold. */
export const schemaExtensions: AnyExtension[] = [
  Page,
  Text,
  TextBlock,
  CodeBlock,
  ...leafBlocks,
  ...tableNodes,
  ...inlineNodes,
  ...marks,
];
