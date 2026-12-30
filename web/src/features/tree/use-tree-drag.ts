import { combine } from "@atlaskit/pragmatic-drag-and-drop/combine";
import {
  draggable,
  dropTargetForElements,
  monitorForElements,
} from "@atlaskit/pragmatic-drag-and-drop/element/adapter";
import { useCallback, useEffect, useRef, useState } from "react";

import { dropAll } from "./drop-several";
import type { Drop, DropMark, Edge, RowList } from "./drop-target";
import { canEdit } from "./names";
import type { ItemRow, PageRow } from "./rows";

/** Names what is dragged as a row of this tree, so nothing else is taken for one. */
const ROW = "zettel:tree-row";
/** How near an edge of the list the pointer starts to scroll it, and how fast at the very edge. */
const SCROLL_ZONE = 36;
const SCROLL_SPEED = 14;

type Data = Record<string | symbol, unknown>;

function rowOf(list: RowList, key: unknown): ItemRow | null {
  const row = typeof key === "string" ? list.rows[list.index.get(key) ?? -1] : undefined;
  return row === undefined || row.kind === "label" ? null : row;
}

function pageOf(list: RowList, key: unknown): PageRow | null {
  const row = rowOf(list, key);
  return row?.kind === "page" ? row : null;
}

/** The upper and the lower part of a row put a page next to it, the middle puts it inside. */
function edgeAt(part: number, row: ItemRow | null): Edge {
  if (row?.kind === "group") return part > 0.7 ? "after" : "into";
  if (part < 0.3) return "before";
  return part > 0.7 ? "after" : "into";
}

/** Where the pointer is on a row: which part, and how many steps from the left edge. */
function pointerOn(
  list: RowList,
  key: string,
  input: { clientX: number; clientY: number },
  row: Element,
) {
  const box = row.getBoundingClientRect();
  const part = (input.clientY - box.top) / Math.max(1, box.height);
  const depth = Math.max(0, Math.floor((input.clientX - box.left - 6) / 16));
  return { [ROW]: key, edge: edgeAt(part, rowOf(list, key)), depth };
}

function readEdge(value: unknown): Edge {
  return value === "before" || value === "after" ? value : "into";
}

function dropFor(
  list: RowList,
  from: readonly PageRow[] | null,
  target: Data | undefined,
): Drop | null {
  const over = target === undefined ? null : rowOf(list, target[ROW]);
  if (from === null || over === null) return null;
  const depth = typeof target?.["depth"] === "number" ? target["depth"] : 0;
  return dropAll(list, from, over, readEdge(target?.["edge"]), depth);
}

const sameMark = (a: DropMark | null, b: DropMark | null) =>
  JSON.stringify(a) === JSON.stringify(b);

/** Scrolls `scroller` while the pointer is near its upper or lower edge, until the result is called. */
function scrollNearEdges(scroller: () => HTMLElement | null, pointer: { y: number | null }) {
  let frame = requestAnimationFrame(function step() {
    const element = scroller();
    if (element !== null && pointer.y !== null) {
      const box = element.getBoundingClientRect();
      const over = Math.max(0, SCROLL_ZONE - (box.bottom - pointer.y));
      const under = Math.max(0, SCROLL_ZONE - (pointer.y - box.top));
      element.scrollTop += ((over - under) / SCROLL_ZONE) * SCROLL_SPEED;
    }
    frame = requestAnimationFrame(step);
  });
  return () => {
    cancelAnimationFrame(frame);
  };
}

export interface TreeDrag {
  /** Makes a row's element something to drag, and to drop on. Returns how to undo that. */
  attach: (element: HTMLElement, key: string) => () => void;
  /** The row that is being dragged. */
  source: string | null;
  /** Where it would land now. */
  mark: DropMark | null;
}

/** What a drag tells the tree. */
export interface DragEvents {
  /** A row was picked up. */
  onStart: (key: string) => void;
  /** The pages that go when `row` is dragged: it alone, or all that are selected. */
  meant: (row: PageRow) => readonly PageRow[];
  /** They were let go where they can go. */
  onDrop: (rows: readonly PageRow[], drop: Drop) => void;
  /** The drag of the row `key` is over, however it ended. Called after `onDrop`. */
  onEnd: (key: string) => void;
}

/**
 * Dragging the pages of the tree. A row is dragged by itself or with the others that are selected,
 * a drop moves their pages to where `dropAll` says, and the list scrolls when the pointer nears its edge. What the keyboard does
 * instead is in `stepMove` and in "Move to…".
 */
export function useTreeDrag(
  list: RowList,
  scroller: () => HTMLElement | null,
  on: DragEvents,
): TreeDrag {
  const now = useRef({ list, scroller, on });
  useEffect(() => {
    now.current = { list, scroller, on };
  });
  const [drag, setDrag] = useState<Pick<TreeDrag, "source" | "mark">>({ source: null, mark: null });

  const attach = useCallback<TreeDrag["attach"]>(
    (element, key) =>
      combine(
        draggable({
          element,
          canDrag: () => {
            const row = pageOf(now.current.list, key);
            // A field on the row, as while renaming, keeps the pointer for selecting text.
            return (
              row !== null && canEdit[row.node.level] && element.querySelector("input") === null
            );
          },
          getInitialData: () => ({ [ROW]: key }),
        }),
        dropTargetForElements({
          element,
          canDrop: ({ source }) => typeof source.data[ROW] === "string",
          getData: ({ input }) => pointerOn(now.current.list, key, input, element),
        }),
      ),
    [],
  );

  useEffect(() => {
    const pointer: { y: number | null } = { y: null };
    let stopScrolling: () => void = () => undefined;
    const meant = (key: unknown) => {
      const row = pageOf(now.current.list, key);
      return row === null ? null : now.current.on.meant(row);
    };
    const end = () => {
      stopScrolling();
      pointer.y = null;
      setDrag({ source: null, mark: null });
    };
    return combine(
      monitorForElements({
        canMonitor: ({ source }) => typeof source.data[ROW] === "string",
        onDragStart: ({ source }) => {
          const key = String(source.data[ROW]);
          now.current.on.onStart(key);
          setDrag({ source: key, mark: null });
          stopScrolling = scrollNearEdges(() => now.current.scroller(), pointer);
        },
        onDrag: ({ source, location }) => {
          pointer.y = location.current.input.clientY;
          const drop = dropFor(
            now.current.list,
            meant(source.data[ROW]),
            location.current.dropTargets[0]?.data,
          );
          const mark = drop?.mark ?? null;
          setDrag((was) => (sameMark(was.mark, mark) ? was : { ...was, mark }));
        },
        onDrop: ({ source, location }) => {
          const rows = meant(source.data[ROW]);
          const drop = dropFor(now.current.list, rows, location.current.dropTargets[0]?.data);
          end();
          const { on: tell } = now.current;
          if (drop !== null && rows !== null) tell.onDrop(rows, drop);
          tell.onEnd(String(source.data[ROW]));
        },
      }),
      end,
    );
  }, []);

  return { attach, ...drag };
}
