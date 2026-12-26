import { combine } from "@atlaskit/pragmatic-drag-and-drop/combine";
import {
  draggable,
  dropTargetForElements,
  monitorForElements,
} from "@atlaskit/pragmatic-drag-and-drop/element/adapter";
import type { Editor } from "@tiptap/core";

import { blockWithId, canEdit } from "../steps";
import { draggedWith, dropBlocks, landingOf } from "./dragged";
import { beforeAt, type Row } from "./drop";
import type { DropPlace, HandleState } from "./held";
import { edgeScroll } from "./scroll";

/** Names what is dragged as blocks of one editor, so that nothing else is taken for them. */
const OWNER = "zettel:blocks";
const GRABBED = "zettel:block";

/** What the browser is told is dragged. It holds nothing: the blocks never leave their editor. */
const CARRIED = "application/x-zettel-blocks";

/**
 * Whether what is dropped was taken by a grip. The drop itself says so, and nothing has to be
 * remembered for it: a drag whose end nobody heard must never keep later drops from the text.
 */
export const isBlockDrag = (event: DragEvent): boolean =>
  event.dataTransfer?.types.includes(CARRIED) === true;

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

/** Where the dragged blocks would land for a pointer there. */
function placeAt(editor: Editor, ids: readonly string[], { clientX, clientY }: Pointer) {
  const before = beforeAt(rowsOf(editor), clientY);
  const left = editor.view.dom.getBoundingClientRect().left;
  const wanted = Math.max(0, Math.floor((clientX - left) / indentStep(editor)));
  return landingOf(editor.state, ids, before, wanted);
}

const isSame = (a: DropPlace | null, b: DropPlace | null): boolean =>
  a?.before === b?.before && a?.indent === b?.indent;

/**
 * Makes the grip drag the block the handle stands at, which is read when the drag begins: the grip
 * goes from block to block with the pointer. Returns how to stop that.
 */
export const gripDrags = (grip: HTMLElement, state: HandleState): (() => void) =>
  draggable({
    element: grip,
    getInitialData: () => ({ [OWNER]: state, [GRABBED]: state.held.get()?.id }),
    getInitialDataForExternal: () => ({ [CARRIED]: "" }),
  });

interface Source {
  source: { data: Record<string, unknown> };
}

/** What is known of the drag that is going on, beside the blocks it takes along. */
interface Going {
  /** Where the pointer is, once it has moved. */
  pointer: Pointer | null;
  /** The block that was taken by the grip. */
  grabbed: string | null;
}

/**
 * Takes the blocks a drag begins with, and tells whether there are any. Nothing is taken on a page
 * that may only be read.
 */
function begin(editor: Editor, { dragged }: HandleState, going: Going, { source }: Source) {
  const id = source.data[GRABBED];
  const ids = typeof id === "string" && canEdit(editor) ? draggedWith(editor, id) : [];
  if (typeof id !== "string" || ids.length === 0) return false;
  going.grabbed = id;
  dragged.set({ ids });
  return true;
}

/** Draws the line where the blocks would land. After the page has scrolled that is elsewhere. */
function drawLine(editor: Editor, state: HandleState, going: Going, hasScrolled: boolean): void {
  const now = state.dragged.get();
  const place = now && going.pointer ? placeAt(editor, now.ids, going.pointer) : null;
  if (hasScrolled || !isSame(place, state.drop.get())) state.drop.set(place);
}

/** The pointer has moved. That counts only while blocks are dragged. */
function moveTo(editor: Editor, state: HandleState, going: Going, pointer: Pointer): void {
  if (!state.dragged.get()) return;
  going.pointer = pointer;
  drawLine(editor, state, going, false);
}

function forget({ dragged, drop: line }: HandleState, going: Going): void {
  going.pointer = null;
  going.grabbed = null;
  dragged.set(null);
  line.set(null);
}

/** The drag is over. Dropped on the page the blocks move; dropped elsewhere, or given up, they stay. */
function finish(editor: Editor, state: HandleState, going: Going, at: Pointer | null): void {
  const now = state.dragged.get();
  const place = now && at ? placeAt(editor, now.ids, at) : null;
  forget(state, going);
  if (now && place) dropBlocks(editor, now.ids, place);
}

/**
 * Follows the drags that begin at the grip of this editor, for as long as the editor lives. It is
 * the editor that listens, not the handle: the handle comes and goes, and a drag whose end nobody
 * hears would never be over. While blocks are dragged a line shows where they would land, and the
 * page scrolls when the pointer is near its top or bottom edge.
 */
export function watchDrags(editor: Editor, state: HandleState) {
  const going: Going = { pointer: null, grabbed: null };
  const isOurs = ({ source }: Source) => source.data[OWNER] === state;
  const scrolling = edgeScroll(editor.view.dom, () => going.pointer?.clientY ?? null);
  const end = () => {
    scrolling.stop();
    forget(state, going);
  };
  const stop = combine(
    dropTargetForElements({ element: editor.view.dom, canDrop: isOurs }),
    monitorForElements({
      canMonitor: isOurs,
      onDragStart: (drag) => {
        if (begin(editor, state, going, drag)) scrolling.start();
      },
      onDrag: ({ location }) => moveTo(editor, state, going, location.current.input),
      // Called however the drag ends: dropped here, dropped elsewhere, or given up with Escape.
      onDrop: ({ location: { current } }) => {
        scrolling.stop();
        finish(editor, state, going, current.dropTargets.length > 0 ? current.input : null);
      },
    }),
  );
  return {
    /** The page has scrolled under the pointer. */
    scrolled: () => drawLine(editor, state, going, true),
    /** The page has changed under the drag, which ends when the block that was grabbed is gone. */
    changed: () => {
      if (blockWithId(editor, going.grabbed) === null) end();
      else drawLine(editor, state, going, false);
    },
    destroy: () => {
      end();
      stop();
    },
  };
}

export type Drags = ReturnType<typeof watchDrags>;
