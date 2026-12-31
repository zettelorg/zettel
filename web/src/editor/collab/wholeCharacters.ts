import type { Node } from "@tiptap/pm/model";
import * as Y from "yjs";

import { idOf } from "../flat/model";
import { aroundWrites, type Written } from "./binding";
import { blockId, blocksOf } from "./blocks";
import { charactersOf, isPlain, sizeOf } from "./characters";
import { liveText } from "./inlineContent";
import { Origins, type Stretch } from "./origins";

/** So many units at the beginning and at the end of a text. */
type Ends = readonly [start: number, end: number];

/** How many of the characters have no more than so many units together, from the first on. */
function fitting(characters: readonly string[], most: number): number {
  let size = 0;
  const over = characters.findIndex((one) => (size += sizeOf([one])) > most);
  return over === -1 ? characters.length : over;
}

/** What two texts begin with, and what they end with behind that, but no more than `most`. */
function commonEnds(old: readonly string[], now: readonly string[], most: Ends): Ends {
  const [shorter, backwards] = [Math.min(old.length, now.length), old.toReversed()];
  let start = 0;
  const longest = Math.min(shorter, fitting(old, most[0]));
  while (start < longest && old[start] === now[start]) start++;
  let end = 0;
  const furthest = Math.min(shorter - start, fitting(backwards, most[1]));
  while (end < furthest && old.at(-1 - end) === now.at(-1 - end)) end++;
  return [sizeOf(old.slice(0, start)), sizeOf(old.slice(old.length - end))];
}

const ANY: Ends = [Infinity, Infinity];

/** How much of the text at a place of the page was there before, from its first letter on and up to its last. */
type Kept = (pos: number, length: number) => Ends;

/** A block as it was, on the page as it was. */
interface Old {
  page: Node;
  node: Node;
  pos: number;
}

/**
 * How much of a text, given the parts of it that were on the page before, stands at the beginning and at the end
 * of what it was. What has come from another block is new here.
 */
function endsIn(
  parts: readonly Stretch[],
  { at, length, old }: { at: number; length: number; old: Old },
): Ends {
  const [first, last] = [parts[0], parts.at(-1)];
  const isOwn = ({ from }: Stretch) => from > old.pos && from < old.pos + old.node.nodeSize;
  const isStart = ({ from }: Stretch) => old.page.resolve(from).nodeBefore?.isText !== true;
  const isEnd = ({ from, len }: Stretch) => old.page.resolve(from + len).nodeAfter?.isText !== true;
  return [
    first?.at === at && isOwn(first) && isStart(first) ? first.len : 0,
    last && last.at + last.len === at + length && isOwn(last) && isEnd(last) ? last.len : 0,
  ];
}

/** Writes the difference, unless the binding would find the same one. Returns whether it did. */
function writeText(text: Y.XmlText, now: string, kept: (length: number) => Ends): boolean {
  const old = liveText(text)
    .map((run) => run.text)
    .join("");
  const [oldUnits, units] = [old.split(""), now.split("")];
  const most = kept(now.length);
  const isLetters = isPlain(old) && isPlain(now);
  const [before, after] = isLetters
    ? [oldUnits, units]
    : [charactersOf(oldUnits), charactersOf(units)];
  const [start, end] = commonEnds(before, after, most);
  const [bindingStart, bindingEnd] = commonEnds(oldUnits, units, ANY);
  if (start === bindingStart && end === bindingEnd) return false;
  text.delete(start, old.length - end - start);
  text.insert(start, now.slice(start, now.length - end));
  return true;
}

/** A node in another one, or all the text between two others, which is one part in Yjs. */
interface Part {
  is: Node | Node[];
  /** Where it begins, counted from the start of the node that it is in. */
  at: number;
}

function partsOf(node: Node): Part[] {
  const parts: Part[] = [];
  let text: Node[] | null = null;
  node.forEach((child, at) => {
    if (!child.isText) {
      text = null;
      parts.push({ is: child, at });
      return;
    }
    if (!text) parts.push({ is: (text = []), at });
    text.push(child);
  });
  return parts;
}

type Pairs = [Y.XmlElement | Y.XmlText, Part][];

/** What is in an element, with the nodes for it, or nothing when they do not go together. */
function pairsIn(element: Y.XmlElement, node: Node): Pairs {
  const [children, parts] = [element.toArray(), partsOf(node)];
  if (children.length !== parts.length) return [];
  return children.flatMap((child, index): Pairs => {
    const part = parts[index];
    if (!part || child instanceof Y.XmlHook) return [];
    return child instanceof Y.XmlText === Array.isArray(part.is) ? [[child, part]] : [];
  });
}

/** Returns whether there was something to write. `start`: where the content of the node begins. */
function writeTexts(element: Y.XmlElement, node: Node, start: number, kept: Kept): boolean {
  const written = pairsIn(element, node).map(([child, { is: part, at }]) => {
    if (child instanceof Y.XmlText) {
      const text = Array.isArray(part) ? part.map((one) => one.text).join("") : null;
      return text !== null && writeText(child, text, (length) => kept(start + at, length));
    }
    return !Array.isArray(part) && writeTexts(child, part, start + at + 1, kept);
  });
  return written.includes(true);
}

/**
 * Where the text is the same already, the binding does not look for what it knows of the old one, and
 * would show and write that again as soon as somebody else changes the table around it.
 */
function remember(mapping: Written["mapping"], element: Y.XmlElement, node: Node): void {
  for (const [child, { is: part }] of pairsIn(element, node)) {
    mapping.set(child, part);
    if (child instanceof Y.XmlElement && !Array.isArray(part)) remember(mapping, child, part);
  }
}

/**
 * The binding compares the text of a block before and after an edit, and writes what is between the
 * first and the last difference. An accent, a skin colour or the second half of a flag can be the same
 * in both, and then it stays with a letter that is not its own. If somebody else rewrites the line at
 * that moment, it is missing in the end. So such an edit is written here, by whole characters.
 *
 * Nor can it tell which of two equal letters is the new one: whoever types "T" in front of "TODO" has typed
 * the second letter for it, and whoever writes "fog" over "fox" has left two letters of that. The editor
 * knows, so what is written over is gone, and what was there stays what it was for whoever follows it.
 */
export const WholeCharacters = aroundWrites("wholeCharacters", (write, written) => {
  const { page, body, changes, mapping } = written;
  const before = new Map<string | null, Old>();
  const former = changes?.[0]?.before;
  former?.forEach((node, pos) => before.set(idOf(node), { page: former, node, pos }));
  let origins: Origins | null = null;
  const blocks = blocksOf(body);
  const own: [Y.XmlElement, Node][] = [];
  page.forEach((node, pos, index) => {
    const [block, id] = [blocks[index], idOf(node)];
    const old = before.get(id);
    if (block === undefined || blockId(block) !== id || old?.node === node) return;
    const kept: Kept = (at, length) => {
      if (!changes || !old) return ANY;
      origins ??= new Origins(changes);
      return endsIn(origins.of(at, length), { at, length, old });
    };
    if (writeTexts(block, node, pos + 1, kept)) own.push([block, node]);
  });
  write();
  for (const [block, node] of own) remember(mapping, block, node);
});
