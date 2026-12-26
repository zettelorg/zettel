import type { KeyboardEvent, PointerEvent, RefObject } from "react";
import { useState } from "react";

import type { FilePartProps } from "./pieces";

export const WIDTH = { min: 10, max: 100, step: 5 };

const clamp = (width: number): number => Math.min(WIDTH.max, Math.max(WIDTH.min, width));

/** The width a picture is stored with, in percent of the text. Without one it fills the line. */
export const widthOf = (stored: unknown): number =>
  typeof stored === "number" ? clamp(Math.round(stored)) : WIDTH.max;

/** Which way an arrow key changes the width. Left makes a picture wider where text runs leftwards. */
function byKey(key: string, isRtl: boolean): number {
  const wider = isRtl ? "ArrowLeft" : "ArrowRight";
  const narrower = isRtl ? "ArrowRight" : "ArrowLeft";
  if (key === wider || key === "ArrowUp") return WIDTH.step;
  return key === narrower || key === "ArrowDown" ? -WIDTH.step : 0;
}

const isRtlAt = (element: Element): boolean => getComputedStyle(element).direction === "rtl";

/** The width that puts the edge of the picture under the pointer. */
function widthAt(room: Element, clientX: number): number {
  const box = room.getBoundingClientRect();
  if (box.width === 0) return WIDTH.max;
  const reach = isRtlAt(room) ? box.right - clientX : clientX - box.left;
  return clamp(Math.round((reach / box.width) * 100));
}

/** The share of the line that the picture takes as it is drawn now. */
function shownWidth(room: Element | null): number {
  const picture = room?.firstElementChild;
  if (!room || !picture) return WIDTH.max;
  const whole = room.getBoundingClientRect().width;
  return whole === 0
    ? WIDTH.max
    : clamp(Math.round((picture.getBoundingClientRect().width / whole) * 100));
}

/**
 * The handle at the side of a picture. While it is dragged the picture follows it; the width is
 * written when it is let go, as one change and one step of undo. The arrow keys change it by a
 * step each. `setAttribute` writes nothing on a page that may only be read.
 */
export function useWidth(part: FilePartProps, room: RefObject<HTMLElement | null>) {
  const isStored = typeof part.node.attrs["width"] === "number";
  const stored = widthOf(part.node.attrs["width"]);
  const [dragged, setDragged] = useState<number | null>(null);
  // A picture without a width is as large as it is, and no wider than the line: it begins there.
  const now = () => (isStored ? stored : shownWidth(room.current));
  const write = (width: number) => {
    if (width !== stored) part.setAttribute("width", "width", width);
  };
  const set = (width: number) => write(clamp(width));
  return {
    width: dragged ?? stored,
    /** Whether the picture has a width of its own, and is not just as large as it is. */
    isSized: dragged !== null || isStored,
    handle: {
      onPointerDown: (event: PointerEvent<HTMLElement>) => {
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        event.currentTarget.focus();
        setDragged(now());
      },
      onPointerMove: (event: PointerEvent<HTMLElement>) => {
        if (dragged !== null && room.current) setDragged(widthAt(room.current, event.clientX));
      },
      onPointerUp: (event: PointerEvent<HTMLElement>) => {
        event.currentTarget.releasePointerCapture(event.pointerId);
        if (dragged !== null) write(dragged);
        setDragged(null);
      },
      onPointerCancel: () => setDragged(null),
      onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
        const ends: Record<string, number> = { Home: WIDTH.min, End: WIDTH.max };
        const by = byKey(event.key, isRtlAt(event.currentTarget));
        const next = ends[event.key] ?? (by === 0 ? null : now() + by);
        if (next === null) return;
        event.preventDefault();
        set(next);
      },
    },
  };
}
