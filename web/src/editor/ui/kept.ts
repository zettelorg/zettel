import type { EditorState } from "@tiptap/pm/state";
import {
  absolutePositionToRelativePosition,
  relativePositionToAbsolutePosition,
  ySyncPluginKey,
} from "@tiptap/y-tiptap";
import * as Y from "yjs";

/** A stretch of text, by its two ends. */
export interface Range {
  from: number;
  to: number;
}

/**
 * A stretch of text that something open is about: the field of a link, a paste that waits for an
 * answer. Its ends are held by the letters they stand at, in the shared document, so they are
 * followed through every change, also those of other people, which reach the editor as whole new
 * blocks that no position survives.
 */
export interface Kept {
  from: Y.RelativePosition;
  to: Y.RelativePosition;
}

const bindingOf = (state: EditorState) => ySyncPluginKey.getState(state)?.binding ?? null;

/** Remembers the stretch. `null` in an editor without a shared document. */
export function keep(state: EditorState, { from, to }: Range): Kept | null {
  const binding = bindingOf(state);
  if (!binding) return null;
  return {
    from: beforeNext(
      binding.doc,
      absolutePositionToRelativePosition(from, binding.type, binding.mapping),
    ),
    to: absolutePositionToRelativePosition(to, binding.type, binding.mapping),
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

/** Where the stretch is now. `null` when its text is gone, or nothing is left between its ends. */
export function rangeOf(state: EditorState, kept: Kept | null): Range | null {
  const binding = bindingOf(state);
  if (!binding || !kept) return null;
  const at = (position: Y.RelativePosition) =>
    relativePositionToAbsolutePosition(binding.doc, binding.type, position, binding.mapping);
  const [from, to] = [at(kept.from), at(kept.to)];
  if (from === null || to === null || from >= to || to > state.doc.content.size) return null;
  return { from, to };
}

/** The same for one place: where something is to be put when an answer has come. */
export function placeOf(state: EditorState, kept: Kept | null): number | null {
  const binding = bindingOf(state);
  if (!binding || !kept) return null;
  return relativePositionToAbsolutePosition(binding.doc, binding.type, kept.from, binding.mapping);
}
