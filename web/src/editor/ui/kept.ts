import type { Node } from "@tiptap/pm/model";
import type { EditorState } from "@tiptap/pm/state";
import {
  absolutePositionToRelativePosition,
  relativePositionToAbsolutePosition,
  ySyncPluginKey,
} from "@tiptap/y-tiptap";
import * as Y from "yjs";

import { idOf, readBlocks } from "../flat/model";

/** A stretch of text, by its two ends. */
export interface Range {
  from: number;
  to: number;
}

/** Stands for anything in a line that is no letter, so that a place in the text counts as in the page. */
const NOT_TEXT = "\ufffc";

/** Where the stretch stood in its block when it was remembered, and what it said. */
interface Stood {
  block: string;
  offset: number;
  text: string;
}

/**
 * A stretch of text that something open is about: the field of a link, a paste that waits for an
 * answer. Its ends are held by the letters they stand at, in the shared document, so they are
 * followed through what other people write. A block that somebody moves or splits is written anew,
 * and those letters are dead then: so the block, the place in it and the words are remembered too,
 * and the text is looked for again.
 */
export interface Kept {
  from: Y.RelativePosition;
  to: Y.RelativePosition;
  /** `null` for a stretch that is not inside one block of text. */
  stood: Stood | null;
}

const bindingOf = (state: EditorState) => ySyncPluginKey.getState(state)?.binding ?? null;

export const lineOf = (node: Node): string =>
  node.textBetween(0, node.content.size, NOT_TEXT, NOT_TEXT);

function standing({ doc }: EditorState, { from, to }: Range): Stood | null {
  const [$from, $to] = [doc.resolve(from), doc.resolve(to)];
  const block = $from.depth === 1 && $from.sameParent($to) ? idOf($from.parent) : null;
  if (block === null) return null;
  const text = lineOf($from.parent).slice($from.parentOffset, $to.parentOffset);
  return { block, offset: $from.parentOffset, text };
}

/** Remembers the stretch. `null` in an editor without a shared document. */
export function keep(state: EditorState, range: Range): Kept | null {
  const binding = bindingOf(state);
  if (!binding) return null;
  const at = (pos: number) =>
    absolutePositionToRelativePosition(pos, binding.type, binding.mapping);
  return {
    from: beforeNext(binding.doc, at(range.from)),
    to: at(range.to),
    stood: standing(state, range),
  };
}

/**
 * The binding ties a place to the letter before it. The start of a stretch belongs to its first
 * letter: what somebody types right in front of it is not part of it.
 */
function beforeNext(doc: Y.Doc, position: Y.RelativePosition): Y.RelativePosition {
  const at = Y.createAbsolutePositionFromRelativePosition(position, doc);
  return at ? Y.createRelativePositionFromTypeIndex(at.type, at.index, 0) : position;
}

/** Where the letters that the ends are tied to stand now, if they are alive and in order. */
export function byLetters(state: EditorState, kept: Kept): Range | null {
  const binding = bindingOf(state);
  if (!binding) return null;
  const at = (position: Y.RelativePosition) =>
    relativePositionToAbsolutePosition(binding.doc, binding.type, position, binding.mapping);
  const [from, to] = [at(kept.from), at(kept.to)];
  if (from === null || to === null || from >= to || to > state.doc.content.size) return null;
  return { from, to };
}

/** A place where the remembered words stand in a block of the page. */
interface Found {
  index: number;
  offset: number;
  from: number;
}

function findWords({ doc }: EditorState, words: string): Found[] {
  const found: Found[] = [];
  doc.forEach((node, pos, index) => {
    if (!node.isTextblock) return;
    const line = lineOf(node);
    for (
      let offset = line.indexOf(words);
      offset !== -1;
      offset = line.indexOf(words, offset + 1)
    ) {
      found.push({ index, offset, from: pos + 1 + offset });
    }
  });
  return found;
}

/**
 * The words again, after their block was written anew: in the block they stood in, nearest to where
 * they stood; else in the block right below it, where a split puts them; else wherever they stand,
 * if that is one place only. `null` when they cannot be told from other words, or are gone.
 */
function byWords(state: EditorState, { block, offset, text }: Stood): Range | null {
  if (text === "") return null;
  const found = findWords(state, text);
  const home = readBlocks(state.doc).find(({ node }) => idOf(node) === block)?.index ?? null;
  const near = (index: number | null) =>
    found
      .filter((place) => place.index === index)
      .toSorted((a, b) => Math.abs(a.offset - offset) - Math.abs(b.offset - offset))[0];
  const [only, second] = found;
  const place = near(home) ?? near(home === null ? null : home + 1) ?? (second ? undefined : only);
  return place ? { from: place.from, to: place.from + text.length } : null;
}

/**
 * Where the stretch is now. `null` when its text is gone, or nothing is left between its ends.
 */
export function rangeOf(state: EditorState, kept: Kept | null): Range | null {
  if (!kept) return null;
  return byLetters(state, kept) ?? (kept.stood && byWords(state, kept.stood));
}
