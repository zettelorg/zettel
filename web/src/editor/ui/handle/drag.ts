import { combine } from "@atlaskit/pragmatic-drag-and-drop/combine";
import {
  draggable,
  dropTargetForElements,
  monitorForElements,
} from "@atlaskit/pragmatic-drag-and-drop/element/adapter";
import type { Editor } from "@tiptap/core";
import { useEffect, type RefObject } from "react";

import { moveBlock } from "../../flat/moving";
import { runAsStep } from "../steps";
import { blockSelection } from "../select/blockSelection";
import { beforeAt, landing, type Row } from "./drop";
import type { HandleState } from "./held";

/** Names what is dragged as a block of this page, so that nothing else is taken for one. */
const BLOCK = "zettel:block";

/** How wide one level of indent is drawn, in pixels. */
export function indentStep(editor: Editor): number {
  const styles = getComputedStyle(editor.view.dom);
  const rem = Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
  return (Number.parseFloat(styles.getPropertyValue("--indent-step")) || 1.5) * rem;
}

const rowsOf = (editor: Editor): Row[] =>
  [...editor.view.dom.children].map((block) => {
    const { top, bottom, height } = block.getBoundingClientRect();
    return height === 0 ? null : { top, bottom };
  });

interface Pointer {
  clientX: number;
  clientY: number;
}

/** Where the dragged block would land for a pointer there. */
function placeAt(editor: Editor, index: number, { clientX, clientY }: Pointer) {
  const before = beforeAt(rowsOf(editor), clientY);
  const left = editor.view.dom.getBoundingClientRect().left;
  const wanted = Math.max(0, Math.floor((clientX - left) / indentStep(editor)));
  return landing(editor.state, index, before, wanted);
}

/** Drops the block, with its children, and leaves it chosen so that the eye finds it again. */
function drop(editor: Editor, index: number, pointer: Pointer): void {
  const place = placeAt(editor, index, pointer);
  if (!place) return;
  runAsStep(editor, moveBlock(index, place));
  const moved = place.before > index ? place.before - 1 : place.before;
  const { state, view } = editor;
  const at = Math.min(moved, state.doc.childCount - 1);
  view.dispatch(state.tr.setSelection(blockSelection(state.doc, at)));
  view.focus();
}

/**
 * Makes the grip drag its block. While it is dragged, a line shows where it would land; the block
 * and its children move when it is dropped, and nothing happens when it is dropped elsewhere.
 */
export function useBlockDrag(
  editor: Editor,
  grip: RefObject<HTMLElement | null>,
  index: number | null,
  { drop: line, dragged }: HandleState,
): void {
  useEffect(() => {
    const element = grip.current;
    if (!element || index === null) return;
    const end = () => {
      line.set(null);
      dragged.set(null);
    };
    return combine(
      draggable({
        element,
        getInitialData: () => ({ [BLOCK]: index }),
        onDragStart: () => dragged.set(index),
      }),
      dropTargetForElements({
        element: editor.view.dom,
        canDrop: ({ source }) => source.data[BLOCK] === index,
      }),
      monitorForElements({
        canMonitor: ({ source }) => source.data[BLOCK] === index,
        onDrag: ({ location }) => {
          const next = placeAt(editor, index, location.current.input);
          const now = line.get();
          const isSame = next?.before === now?.before && next?.indent === now?.indent;
          if (!isSame) line.set(next);
        },
        onDrop: ({ location }) => {
          const isOverPage = location.current.dropTargets.length > 0;
          end();
          if (isOverPage) drop(editor, index, location.current.input);
        },
      }),
    );
  }, [editor, grip, index, line, dragged]);
}
