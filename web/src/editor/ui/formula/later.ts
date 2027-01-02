import type { AnyExtension } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";

import { drawnLater } from "../drawnLater";

/** Whether a block has a formula in it. What changes is another node, so each is looked at once. */
const known = new WeakMap<Node, boolean>();

function hasFormula(block: Node): boolean {
  const before = known.get(block);
  if (before !== undefined) return before;
  let has = false;
  block.descendants((node) => {
    has ||= node.marks.some(({ type }) => type.name === "math");
    return !has;
  });
  known.set(block, has);
  return has;
}

/** Formulas in a line, drawn once the page has one. Until then, and without what draws them, they are their source. */
export const formulas = (): AnyExtension =>
  drawnLater("formulas", {
    wanted: ({ doc }) => doc.children.some(hasFormula),
    load: async (editor) => (await import("./drawing")).formulaDrawing(editor),
  });
