import type { KeyboardEvent, PointerEvent, RefObject } from "react";
import { useState } from "react";

import type { ImageAlign } from "@/api/types";

import { focusText } from "../../focusText";
import { alignOf } from "./align";
import type { FilePartProps } from "./pieces";
import { WIDTH, widthOf, within } from "./shape";

/**
 * Which way an arrow key changes the width: away from the picture makes it wider. The handle is on
 * its left where text runs leftwards, and where the picture is at the end of the line.
 */
function byKey(key: string, isOnLeft: boolean): number {
  const wider = isOnLeft ? "ArrowLeft" : "ArrowRight";
  const narrower = isOnLeft ? "ArrowRight" : "ArrowLeft";
  if (key === wider || key === "ArrowUp") return WIDTH.step;
  return key === narrower || key === "ArrowDown" ? -WIDTH.step : 0;
}

const isRtlAt = (element: Element): boolean => getComputedStyle(element).direction === "rtl";

/** The width that puts the edge of the picture under the pointer. One in the middle grows on both sides. */
function widthAt(room: Element, clientX: number, align: ImageAlign): number {
  const box = room.getBoundingClientRect();
  if (box.width === 0) return WIDTH.max;
  const fromStart = isRtlAt(room) ? box.right - clientX : clientX - box.left;
  const reach = {
    start: fromStart,
    center: 2 * fromStart - box.width,
    end: box.width - fromStart,
  } satisfies Record<ImageAlign, number>;
  return within((reach[align] / box.width) * 100);
}

/** The share of the line that the picture takes as it is drawn now. */
function shownWidth(room: Element | null): number {
  const picture = room?.firstElementChild;
  if (!room || !picture) return WIDTH.max;
  const whole = room.getBoundingClientRect().width;
  return whole === 0 ? WIDTH.max : within((picture.getBoundingClientRect().width / whole) * 100);
}

/**
 * The handle at the side of a picture. While it is dragged the picture follows it; the width is
 * written when it is let go, as one change and one step of undo, and the keyboard is in the text
 * again: whoever pulls with the mouse goes on writing. The arrow keys change the width by a step
 * each, and leave the keyboard on the handle. `setAttribute` writes nothing on a page that may only
 * be read.
 */
export function useWidth(part: FilePartProps, room: RefObject<HTMLElement | null>) {
  const isStored = typeof part.node.attrs["width"] === "number";
  const stored = widthOf(part.node.attrs["width"]);
  const align = alignOf(part.node);
  const [dragged, setDragged] = useState<number | null>(null);
  // A picture without a width is as large as it is, and no wider than the line: it begins there.
  const now = () => (isStored ? stored : shownWidth(room.current));
  const write = (width: number) => {
    if (width !== stored) part.setAttribute("width", "width", width);
  };
  /** The pull is over, however it ended. */
  const letGo = () => {
    setDragged(null);
    focusText(part.editor);
  };
  return {
    width: dragged ?? stored,
    /** Whether the picture has a width of its own, and is not just as large as it is. */
    isSized: dragged !== null || isStored,
    handle: {
      onPointerDown: (event: PointerEvent<HTMLElement>) => {
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        setDragged(now());
      },
      onPointerMove: (event: PointerEvent<HTMLElement>) => {
        if (dragged !== null && room.current)
          setDragged(widthAt(room.current, event.clientX, align));
      },
      onPointerUp: (event: PointerEvent<HTMLElement>) => {
        event.currentTarget.releasePointerCapture(event.pointerId);
        if (dragged !== null) write(dragged);
        letGo();
      },
      // A pull that the browser took over, for scrolling or another window, changes nothing.
      onPointerCancel: letGo,
      onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
        const ends: Record<string, number> = { Home: WIDTH.min, End: WIDTH.max };
        const by = byKey(event.key, isRtlAt(event.currentTarget) !== (align === "end"));
        const next = ends[event.key] ?? (by === 0 ? null : now() + by);
        if (next === null) return;
        event.preventDefault();
        write(within(next));
      },
    },
  };
}
