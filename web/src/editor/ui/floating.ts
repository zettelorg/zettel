import type { Editor } from "@tiptap/core";
import type { EditorState } from "@tiptap/pm/state";
import { useCallback } from "react";

import type { Range } from "./kept";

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
  // Where there is room on neither side, or the place is not in the window, it covers some of the text.
  const top = Math.max(EDGE, Math.min(isBelow ? below : above, window.innerHeight - height - EDGE));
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

/** What every floating part of the editor shares: its layer, and a place the code below sets. */
export const floating = "fixed z-(--layer-overlay)";

/** The text a floating element is about, as the page is now. `null` when it is about none. */
export type Where = (state: EditorState) => Range | null;

const CUTS_OFF = /auto|scroll|hidden|clip/;

/** The elements around the text that cut off what scrolls out of them. */
function framesOf(editor: Editor): Element[] {
  const frames: Element[] = [];
  for (let at: Element | null = editor.view.dom; at; at = at.parentElement) {
    const { overflowX, overflowY } = getComputedStyle(at);
    if (CUTS_OFF.test(overflowX + overflowY)) frames.push(at);
  }
  return frames;
}

/** Whether a part of the place can be seen: in the window, and in whatever scrolls around it. */
function isInView(place: Box, frames: readonly Element[]): boolean {
  const all: Box[] = [
    { top: 0, left: 0, bottom: window.innerHeight, right: window.innerWidth },
    ...frames.map((frame) => frame.getBoundingClientRect()),
  ];
  return all.every(
    (frame) =>
      place.bottom >= frame.top &&
      place.top <= frame.bottom &&
      place.right >= frame.left &&
      place.left <= frame.right,
  );
}

/** Does it at most once a frame, however often it is asked for. */
function oncePerFrame(act: () => void) {
  let frame: number | null = null;
  return {
    ask: () => {
      frame ??= requestAnimationFrame(() => {
        frame = null;
        act();
      });
    },
    stop: () => {
      if (frame !== null) cancelAnimationFrame(frame);
      frame = null;
    },
  };
}

interface Floating {
  side: Side;
  /** For what somebody types in, or waits for: it is not hidden when its text scrolls away. */
  stays: boolean;
}

/**
 * Keeps a floating element at its text for as long as it is drawn. It is put there at once, and
 * again whenever the text may be elsewhere on the screen: after a change of the page, when anything
 * around the text scrolls, and when the window or the element changes its size. While the text cannot
 * be seen, the element is hidden, unless it `stays`: then it is at the edge that the text is behind.
 * Gives back what ends this.
 */
function follow(
  editor: Editor,
  element: HTMLElement,
  where: Where,
  { side, stays }: Floating,
): () => void {
  const frames = framesOf(editor);
  const put = () => {
    const range = editor.isDestroyed ? null : where(editor.state);
    const place = range && boxOf(editor, range.from, range.to);
    const isSeen = place !== null && (stays || isInView(place, frames));
    element.style.visibility = isSeen ? "" : "hidden";
    if (isSeen) floatAt(element, place, side);
  };
  const moved = oncePerFrame(put);
  put();
  editor.on("transaction", moved.ask);
  // A scroll does not bubble: only on its way down is it seen here, whatever scrolls.
  document.addEventListener("scroll", moved.ask, { capture: true, passive: true });
  window.addEventListener("resize", moved.ask);
  // What a block draws can come after the change that made it, as a picture or a card does: the
  // text below it is then elsewhere, and has not changed.
  const grown = new ResizeObserver(moved.ask);
  grown.observe(editor.view.dom);
  grown.observe(element);
  return () => {
    moved.stop();
    grown.disconnect();
    editor.off("transaction", moved.ask);
    document.removeEventListener("scroll", moved.ask, { capture: true });
    window.removeEventListener("resize", moved.ask);
  };
}

/**
 * The `ref` of an element that floats at a stretch of text: a bar, a field, a menu. `where` has to
 * be the same function from one drawing to the next, or the element is taken up anew each time.
 */
export function useFloating(
  editor: Editor,
  where: Where,
  side: Side = "below",
  { stays = false }: Partial<Pick<Floating, "stays">> = {},
) {
  return useCallback(
    // React calls it with the element that was drawn, and what it gives back when that goes.
    (element: HTMLElement | null) =>
      element ? follow(editor, element, where, { side, stays }) : undefined,
    [editor, where, side, stays],
  );
}

/** A finger holds the text it has marked, and the system draws its own menu above it. */
export const isTouch = (): boolean => window.matchMedia("(pointer: coarse)").matches;
