import type { KeyboardEvent, PointerEvent, RefObject } from "react";
import { useState } from "react";

import type { BlockId } from "@/api/types";
import { clamp } from "@/lib/clamp";

import { idOf } from "../../../flat/model";
import { HTML_HEIGHT } from "../../../schema/codeBlock";
import type { BlockPartProps } from "../../blocks/portals";

/** The highest a block becomes by itself. */
export const MOST_BY_ITSELF = 600;

/** Until it has said how high it is, a block that nobody has seen yet is so high. */
const UNKNOWN = 120;

const STEP = 20;

/** After so many times that a block has grown and shrunk again, it only grows: the page stands still. */
const MOST_TURNS = 6;

export interface Own {
  height: number;
  isGrowing: boolean;
  turns: number;
}

/** The height by itself after what a block has said about it. */
export function follow(own: Own | null, said: number): Own {
  const height = clamp(Math.ceil(said), HTML_HEIGHT.min, MOST_BY_ITSELF);
  if (own === null) return { height, isGrowing: true, turns: 0 };
  if (height === own.height) return own;
  const isGrowing = height > own.height;
  if (!isGrowing && own.turns >= MOST_TURNS) return own;
  return { height, isGrowing, turns: own.turns + (isGrowing === own.isGrowing ? 0 : 1) };
}

/**
 * How high blocks were when they were last drawn, so that one that is drawn again does not jump.
 * Those without a name share one.
 */
const known = new Map<BlockId | null, Own>();

const within = (height: number): number =>
  clamp(Math.round(height), HTML_HEIGHT.min, HTML_HEIGHT.max);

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
