import type { Node } from "@tiptap/pm/model";

import { readBy } from "@/ui/shown/code/read";

import { type Drawing, drawnLater } from "../drawnLater";
import "./code.css";

/** The grammar that reads a block of code; no other kind of block names a language. */
export const grammarOf = (node: Node) => readBy(node.attrs["language"], node.content.size);

/**
 * The colours of code, fetched with the grammars once the page has code that one of them can read:
 * a page without code never asks for that file.
 */
export const codeHighlight = (
  load: () => Promise<Drawing> = async () => (await import("./colours")).codeColours(),
) =>
  drawnLater("codeHighlight", {
    wanted: ({ doc }) => doc.children.some((node) => grammarOf(node) !== null),
    load,
  });
