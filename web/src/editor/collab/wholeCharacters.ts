import type { Node } from "@tiptap/pm/model";
import * as Y from "yjs";

import { idOf } from "../flat/model";
import { aroundWrites, type Written } from "./binding";
import { blockId, blocksOf } from "./blocks";
import { charactersOf, isPlain, sizeOf } from "./characters";
import { liveText } from "./inlineContent";

/** What two texts begin with, and what they end with behind that, in units. */
function commonEnds(old: readonly string[], now: readonly string[]): [number, number] {
  const most = Math.min(old.length, now.length);
  let start = 0;
  while (start < most && old[start] === now[start]) start++;
  let end = 0;
  while (end < most - start && old.at(-1 - end) === now.at(-1 - end)) end++;
  return [sizeOf(old.slice(0, start)), sizeOf(old.slice(old.length - end))];
}

/** Writes the difference, unless the binding would find the same one. Returns whether it did. */
function writeText(text: Y.XmlText, now: string): boolean {
  const old = liveText(text)
    .map((run) => run.text)
    .join("");
  if (old === now || (isPlain(old) && isPlain(now))) return false;
  const [oldUnits, units] = [old.split(""), now.split("")];
  const [start, end] = commonEnds(charactersOf(oldUnits), charactersOf(units));
  const [unitStart, unitEnd] = commonEnds(oldUnits, units);
  if (start === unitStart && end === unitEnd) return false;
  text.delete(start, old.length - end - start);
  text.insert(start, now.slice(start, now.length - end));
  return true;
}

/** The nodes in one, where all the text between two others is one part, as in Yjs. */
function partsOf(node: Node): (Node | Node[])[] {
  const parts: (Node | Node[])[] = [];
  let text: Node[] | null = null;
  node.forEach((child) => {
    if (!child.isText) {
      text = null;
      parts.push(child);
      return;
    }
    if (!text) parts.push((text = []));
    text.push(child);
  });
  return parts;
}

type Pairs = [Y.XmlElement | Y.XmlText, Node | Node[]][];

/** What is in an element, with the nodes for it, or nothing when they do not go together. */
function pairsIn(element: Y.XmlElement, node: Node): Pairs {
  const [children, parts] = [element.toArray(), partsOf(node)];
  if (children.length !== parts.length) return [];
  return children.flatMap((child, index): Pairs => {
    const part = parts[index];
    if (!part || child instanceof Y.XmlHook) return [];
    return child instanceof Y.XmlText === Array.isArray(part) ? [[child, part]] : [];
  });
}

/** Returns whether there was something to write. */
function writeTexts(element: Y.XmlElement, node: Node): boolean {
  const written = pairsIn(element, node).map(([child, part]) => {
    if (child instanceof Y.XmlText) {
      return Array.isArray(part) && writeText(child, part.map(({ text }) => text).join(""));
    }
    return !Array.isArray(part) && writeTexts(child, part);
  });
  return written.includes(true);
}

/**
 * Where the text is the same already, the binding does not look for what it knows of the old one, and
 * would show and write that again as soon as somebody else changes the table around it.
 */
function remember(mapping: Written["mapping"], element: Y.XmlElement, node: Node): void {
  for (const [child, part] of pairsIn(element, node)) {
    mapping.set(child, part);
    if (child instanceof Y.XmlElement && !Array.isArray(part)) remember(mapping, child, part);
  }
}

/**
 * The binding compares the text of a block before and after an edit, and writes what is between the
 * first and the last difference. An accent, a skin colour or the second half of a flag can be the same
 * in both, and then it stays with a letter that is not its own. If somebody else rewrites the line at
 * that moment, it is missing in the end. So such an edit is written here, by whole characters.
 */
export const WholeCharacters = aroundWrites("wholeCharacters", (write, written) => {
  const { page, body, changes, mapping } = written;
  const before = new Map(changes?.[0]?.before.children.map((node) => [idOf(node), node]));
  const blocks = blocksOf(body);
  const own = page.children.flatMap((node, index): [Y.XmlElement, Node][] => {
    const block = blocks[index];
    const isSame = block !== undefined && blockId(block) === idOf(node);
    const isWritten = isSame && before.get(idOf(node)) !== node && writeTexts(block, node);
    return isWritten ? [[block, node]] : [];
  });
  write();
  for (const [block, node] of own) remember(mapping, block, node);
});
