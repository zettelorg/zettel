import { mergeAttributes, Node, type AnyExtension } from "@tiptap/core";
import { HardBreak } from "@tiptap/extension-hard-break";

import { idAttribute, textAttribute } from "./attributes";

/** Stores ids only. The name to show depends on the reader, so a node view adds it. */
const Mention = Node.create({
  name: "mention",
  group: "inline",
  inline: true,
  atom: true,
  selectable: false,
  addAttributes: () => ({ id: idAttribute, userId: textAttribute("userId") }),
  parseHTML: () => [{ tag: "span[data-user-id]" }],
  renderHTML: ({ HTMLAttributes }) => ["span", mergeAttributes(HTMLAttributes), "@"],
});

const PageLink = Node.create({
  name: "pageLink",
  group: "inline",
  inline: true,
  atom: true,
  addAttributes: () => ({ pageId: textAttribute("pageId") }),
  parseHTML: () => [{ tag: "a[data-page-id]" }],
  renderHTML: ({ HTMLAttributes }) => ["a", mergeAttributes(HTMLAttributes), "Page"],
});

export const inlineNodes: AnyExtension[] = [HardBreak, Mention, PageLink];

const INLINE_NODES: ReadonlySet<string> = new Set(inlineNodes.map(({ name }) => name));

export const isInlineNode = (name: string): boolean => INLINE_NODES.has(name);

/**
 * What stands for an inline node where only plain text may be, as in a code block. The addresses
 * are those a link would have, so that nothing is lost by turning a block into code.
 */
export function inlineNodeAsText(name: string, attributes: Record<string, unknown>): string {
  if (name === "hardBreak") return "\n";
  const [scheme, id] =
    name === "mention" ? ["user", attributes["userId"]] : ["page", attributes["pageId"]];
  return typeof id === "string" ? `zettel:${scheme}/${id}` : " ";
}
