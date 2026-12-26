import { combine } from "@atlaskit/pragmatic-drag-and-drop/combine";
import {
  draggable,
  dropTargetForElements,
} from "@atlaskit/pragmatic-drag-and-drop/element/adapter";
import { useCallback, useState } from "react";

/** Names what is dragged as a favourite, so that nothing else is taken for one. */
const FAVOURITE = "zettel:favourite";

/** Where a dragged row would land: above or below the row with this key. */
export interface DropPlace {
  key: string;
  edge: "before" | "after";
}

/**
 * On which side of a row a dragged one would land: above it while the pointer is in its upper
 * half, below it from the middle on.
 */
export function edgeAt(top: number, height: number, y: number): DropPlace["edge"] {
  return y < top + height / 2 ? "before" : "after";
}

const edgeOn = (row: Element, y: number) => {
  const box = row.getBoundingClientRect();
  return edgeAt(box.top, box.height, y);
};

/**
 * Dragging the rows of a short list into another order. `rowRef(key)` goes on each row; `place`
 * is where the dragged one would land right now, for a line to show it; `onDrop` is told where it
 * was let go. The keyboard has its own way, which the list provides.
 */
export function useReorder(onDrop: (dragged: string, place: DropPlace) => void) {
  const [place, setPlace] = useState<DropPlace | null>(null);

  const rowRef = useCallback(
    (key: string) => (row: HTMLElement | null) => {
      if (row === null) return undefined;
      const over = (y: number): DropPlace => ({ key, edge: edgeOn(row, y) });
      return combine(
        draggable({ element: row, getInitialData: () => ({ [FAVOURITE]: key }) }),
        dropTargetForElements({
          element: row,
          canDrop: ({ source }) => typeof source.data[FAVOURITE] === "string",
          onDrag: ({ location }) => setPlace(over(location.current.input.clientY)),
          onDragLeave: () => setPlace(null),
          onDrop: ({ source, location }) => {
            setPlace(null);
            const dragged = source.data[FAVOURITE];
            if (typeof dragged === "string" && dragged !== key) {
              onDrop(dragged, over(location.current.input.clientY));
            }
          },
        }),
      );
    },
    [onDrop],
  );

  return { rowRef, place };
}
