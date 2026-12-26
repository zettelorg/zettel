import * as Y from "yjs";

import { aroundWrites } from "./binding";

/** Whatever holds text or inline nodes, by its name in the document. */
export const TEXT_HOLDERS = ["textBlock", "codeBlock", "tableCell", "tableHeader"] as const;

const HOLDERS: ReadonlySet<string> = new Set(TEXT_HOLDERS);

/** Every holder in `parent`, in the order of the page. */
export const holdersOf = (parent: Y.XmlFragment): Y.XmlElement[] =>
  parent.toArray().flatMap((child) => {
    if (!(child instanceof Y.XmlElement)) return [];
    return HOLDERS.has(child.nodeName) ? [child] : holdersOf(child);
  });

/** Gives every empty holder in `parent` an empty `Y.XmlText`. */
export function fillTextSlots(parent: Y.XmlFragment): void {
  if (parent instanceof Y.XmlElement && HOLDERS.has(parent.nodeName)) {
    if (parent.length === 0) parent.insert(0, [new Y.XmlText()]);
    return;
  }
  for (const child of parent.toArray()) if (child instanceof Y.XmlElement) fillTextSlots(child);
}

/**
 * The binding stores an empty block without a text node. When two people start typing in it, each
 * creates one, and the binding later joins the two by copying one into the other, which loses or
 * scrambles text. With the text node created together with the block, both type into the same one.
 */
export const TextSlots = aroundWrites("textSlots", (write, _page, transaction) => {
  write();
  for (const [type, keys] of transaction.changed) {
    if (keys.has(null) && type instanceof Y.XmlFragment) fillTextSlots(type);
  }
});
