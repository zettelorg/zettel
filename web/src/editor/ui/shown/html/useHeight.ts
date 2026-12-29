import type { KeyboardEvent, PointerEvent, RefObject } from "react";
import { useState } from "react";

import type { BlockId } from "@/api/types";
import { follow, HTML_HEIGHT, type Own, UNKNOWN, within } from "@/ui/shown/html";

import { idOf } from "../../../flat/model";
import type { BlockPartProps } from "../../blocks/portals";

const STEP = 20;

/**
 * How high blocks were when they were last drawn, so that one that is drawn again does not jump.
 * Those without a name share one.
 */
const known = new Map<BlockId | null, Own>();

/** The height by itself: that of what is shown, within limits. */
function useOwnHeight(id: BlockId | null, said: number | null): number {
  if (said !== null) known.set(id, follow(known.get(id) ?? null, said));
  return known.get(id)?.height ?? UNKNOWN;
}

/**
 * How high an HTML block is, and the handle at its lower edge. While it is dragged the block
 * follows; the height is written when it is let go, as one step of undo. The arrow keys change it
 * by a step each.
 */
export function useHeight(
  { node, setAttribute }: BlockPartProps,
  room: RefObject<HTMLElement | null>,
  said: number | null,
) {
  const own = useOwnHeight(idOf(node), said);
  const attribute: unknown = node.attrs["height"];
  const stored = typeof attribute === "number" ? within(attribute) : null;
  const [dragged, setDragged] = useState<number | null>(null);
  const height = dragged ?? stored ?? own;
  const write = (next: number | null) => {
    if (next !== stored) setAttribute("height", "height", next);
  };
  const keys: Record<string, number> = {
    ArrowUp: height - STEP,
    ArrowDown: height + STEP,
    Home: HTML_HEIGHT.min,
    End: HTML_HEIGHT.max,
  };
  const letGo = () => setDragged(null);
  return {
    height,
    isStored: stored !== null,
    isDragged: dragged !== null,
    /** As high as what it shows, again. */
    reset: () => write(null),
    handle: {
      onPointerDown: (event: PointerEvent<HTMLElement>) => {
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        setDragged(height);
      },
      onPointerMove: (event: PointerEvent<HTMLElement>) => {
        const top = room.current?.getBoundingClientRect().top;
        if (dragged !== null && top !== undefined) setDragged(within(event.clientY - top));
      },
      onPointerUp: () => {
        if (dragged !== null) write(dragged);
        letGo();
      },
      // A pull that the browser took over, for scrolling or another window, changes nothing.
      onPointerCancel: letGo,
      onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
        const next = keys[event.key];
        if (next === undefined) return;
        event.preventDefault();
        write(within(next));
      },
    },
  };
}
