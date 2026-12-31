import type { Block } from "@/api/types";

import { runAsStep } from "../steps";
import type { OpenPage } from "../testing";
import { replaceMarked } from "./apply";
import { blocksIn } from "./marked";
import { paragraph } from "./testing";
import { nodesOf } from "./toPage";

/** What the tests of a suggestion on the page have in common. */

export const lines = ({ editor }: OpenPage) =>
  editor.state.doc.children.map((node) => node.textContent);
export const ids = ({ editor }: OpenPage) =>
  editor.state.doc.children.map((node): unknown => node.attrs["id"]);

export const THREAD = "0190b2f0-7c3a-7e4b-9a51-0242ac1200a1";
export const kinds = ({ editor }: OpenPage) =>
  editor.state.doc.children.map((node): unknown => node.attrs["kind"]);
export const bullet = (text: string): Block => ({
  ...paragraph(text),
  content: { type: "bulleted", text: [{ type: "text", text, marks: [] }] },
});

/** The words that have this mark. */
export function wordsWith({ editor }: OpenPage, mark: string): string {
  const words: string[] = [];
  editor.state.doc.descendants((node) => {
    if (node.marks.some(({ type }) => type.name === mark)) words.push(node.text ?? "");
  });
  return words.join("");
}

/** Puts the blocks in the place of what is marked, as the button does. */
export function replace(page: OpenPage, change: (blocks: Block[]) => Block[]): void {
  const { editor } = page;
  const { from, to } = editor.state.selection;
  const nodes = nodesOf(editor.schema, change(blocksIn(editor.state, { from, to })));
  runAsStep(editor, "help", (state, dispatch) => {
    const tr = replaceMarked(state, { from, to }, nodes);
    if (tr) dispatch?.(tr);
    return tr !== null;
  });
}

export const reworded =
  (old: string, now: string) =>
  (blocks: Block[]): Block[] =>
    // A copy: whoever gave the blocks keeps them as they were.
    blocks
      .map((block) => structuredClone(block))
      .map((block) => {
        if ("text" in block.content && Array.isArray(block.content.text))
          for (const piece of block.content.text)
            if (piece.type === "text") piece.text = piece.text.replaceAll(old, now);
        return block;
      });
