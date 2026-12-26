import type { Editor } from "@tiptap/core";

/** A place on the screen, as `coordsAtPos` gives it. */
export interface Box {
  top: number;
  bottom: number;
  left: number;
  right: number;
}

const GAP = 6;
const EDGE = 12;

export type Side = "above" | "below";

/**
 * Puts a floating element next to a place in the text: on the side asked for when there is room,
 * else on the other, and never outside the window. `align` says which point of the element stands
 * at the place: its start, or its middle.
 */
export function floatAt(
  element: HTMLElement,
  anchor: Box,
  side: Side = "below",
  align: "start" | "center" = "start",
): void {
  const { width, height } = element.getBoundingClientRect();
  const below = anchor.bottom + GAP;
  const above = anchor.top - GAP - height;
  const fitsBelow = below + height + EDGE <= window.innerHeight;
  const fitsAbove = above >= EDGE;
  const isBelow = side === "below" ? fitsBelow || !fitsAbove : !fitsAbove && fitsBelow;
  const top = isBelow ? below : Math.max(EDGE, above);
  const wanted = align === "center" ? (anchor.left + anchor.right) / 2 - width / 2 : anchor.left;
  const left = Math.max(EDGE, Math.min(wanted, window.innerWidth - width - EDGE));
  Object.assign(element.style, { top: `${top}px`, left: `${left}px` });
}

/** The place of the text between two positions: from the top of its first line to its end. */
export function boxOf(editor: Editor, from: number, to = from): Box {
  const start = editor.view.coordsAtPos(from);
  const end = editor.view.coordsAtPos(to, -1);
  const isOneLine = end.top < start.bottom;
  return {
    top: start.top,
    bottom: Math.max(start.bottom, end.bottom),
    left: isOneLine ? start.left : Math.min(start.left, end.left),
    right: isOneLine ? end.right : Math.max(start.right, end.right),
  };
}

/** What every floating part of the editor shares: its layer, and a place the code above sets. */
export const floating = "fixed z-(--layer-overlay)";

/** A finger holds the text it has marked, and the system draws its own menu above it. */
export const isTouch = (): boolean => window.matchMedia("(pointer: coarse)").matches;
