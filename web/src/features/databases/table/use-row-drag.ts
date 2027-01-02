import {
  draggable,
  dropTargetForElements,
  monitorForElements,
} from "@atlaskit/pragmatic-drag-and-drop/element/adapter";
import { useCallback, useEffect, useEffectEvent, useId, useRef, useState } from "react";

import { parseId } from "@/api/boundary";
import type { GroupKey, PageId } from "@/api/types";
import { scrollersAround, scrollNearEdges } from "@/lib/scroll-edges";

import { useShown } from "../context";
import type { Put } from "../use-put";
import { type Dragged, type Landing, landingAt } from "./drop";
import type { Line } from "./lines";

/** The name of the table that a row is dragged in: there can be several on the screen. */
const TABLE = "zettel:table";
const ROW = "zettel:table-row";
const LINE = "zettel:table-line";

type Data = Record<string | symbol, unknown>;

export interface RowDrag {
  /** The row that is being dragged. */
  dragged: Dragged | null;
  /** The line where it would go now. */
  mark: Landing["mark"] | null;
  /** Makes an element of a row what the row is dragged by. Returns how to undo that. */
  attachRow: (element: HTMLElement, set: GroupKey, id: PageId) => () => void;
  /** Makes a line something to let a row go over. */
  attachLine: (element: HTMLElement, key: string) => () => void;
}

/** Rows that are marked. */
export interface Marked {
  ids: readonly PageId[];
  /** How many lines that is, with those of rows that have not been read. */
  count: number;
}

/** What is dragged, and how many rows were meant by it. */
interface Held extends Dragged {
  count: number;
}

interface Options {
  lines: readonly Line[];
  put: Put;
  /** The rows that were marked when the pointer went down: the press itself lets go of them. */
  marked: () => Marked;
  /** What the table scrolls in. */
  scroller: () => HTMLElement | null;
  /** A row was put somewhere, and is a line of this list now. */
  onPut: (id: PageId, set: GroupKey) => void;
}

const sameMark = (one: Landing["mark"] | null, other: Landing["mark"] | null): boolean =>
  one?.key === other?.key && one?.edge === other?.edge;

/**
 * Rows that are dragged to another place in the table, or into another group: one, or all that are marked. The row stays where it was taken, and a line says
 * where it would go. Meanwhile nothing in the table moves but by the pointer at its edge.
 */
export function useRowDrag({ lines, put: puts, marked, scroller, onPut }: Options): RowDrag {
  const { sheet, rows, view } = useShown();
  const { put, putMany, isOrdered } = puts;
  const table = useId();
  const [dragged, setDragged] = useState<Held | null>(null);
  const [mark, setMark] = useState<Landing["mark"] | null>(null);

  const landing = (data: Data | undefined): Landing | null => {
    const line = lines.find(({ key }) => key === data?.[LINE]);
    if (dragged === null || line === undefined) return null;
    const half = data?.["half"] === "below" ? "below" : "above";
    return landingAt(line, half, dragged, { sets: rows.sets, isOrdered });
  };
  const end = () => {
    setDragged(null);
    setMark(null);
    sheet.freeze(false);
  };
  const onStart = useEffectEvent((data: Data) => {
    const [from = "", raw] = String(data[ROW]).split("|");
    const id = parseId("PageId", raw);
    if (id === null) return;
    sheet.freeze(true);
    // In another group a row gets another value, and that is one change for each of them: there a row goes by itself.
    const { ids, count } = marked();
    const isOne = view.group_by !== null || !ids.includes(id);
    setDragged(isOne ? { id, from, all: [id], count: 1 } : { id, from, all: ids, count });
  });
  const onDrag = useEffectEvent((data: Data | undefined) => {
    const next = landing(data)?.mark ?? null;
    if (!sameMark(mark, next)) setMark(next);
  });
  const onDrop = useEffectEvent((data: Data | undefined) => {
    const at = landing(data);
    const { sets } = rows;
    end();
    if (at === null || dragged === null) return;
    const { set, spot } = at;
    const { id, from, all, count } = dragged;
    const isPut =
      count > 1 ? putMany(all, { set, spot, sets, count }) : put({ id, from, set, spot, sets });
    if (isPut) onPut(id, set);
  });
  const around = useEffectEvent(() => scrollersAround(scroller()));

  useEffect(() => {
    const pointer: { y: number | null } = { y: null };
    let stopScrolling: () => void = () => undefined;
    const stop = monitorForElements({
      canMonitor: ({ source }) => source.data[TABLE] === table,
      onDragStart: ({ source }) => {
        onStart(source.data);
        const all = around();
        stopScrolling = scrollNearEdges(() => all, pointer);
      },
      onDrag: ({ location }) => {
        pointer.y = location.current.input.clientY;
        onDrag(location.current.dropTargets[0]?.data);
      },
      onDrop: ({ location }) => {
        stopScrolling();
        pointer.y = null;
        onDrop(location.current.dropTargets[0]?.data);
      },
    });
    return () => {
      stopScrolling();
      stop();
    };
  }, [table]);
  const isDragging = dragged !== null;
  const held = useRef(isDragging);
  useEffect(() => {
    held.current = isDragging;
  }, [isDragging]);
  // The view can go in the middle of a drag.
  useEffect(
    () => () => {
      if (held.current) sheet.freeze(false);
    },
    [sheet],
  );

  const attachRow = useCallback<RowDrag["attachRow"]>(
    (element, set, id) =>
      draggable({ element, getInitialData: () => ({ [TABLE]: table, [ROW]: `${set}|${id}` }) }),
    [table],
  );
  const attachLine = useCallback<RowDrag["attachLine"]>(
    (element, key) =>
      dropTargetForElements({
        element,
        canDrop: ({ source }) => source.data[TABLE] === table,
        getData: ({ input }) => {
          const box = element.getBoundingClientRect();
          const half = input.clientY > box.top + box.height / 2 ? "below" : "above";
          return { [LINE]: key, half };
        },
      }),
    [table],
  );
  return { dragged, mark, attachRow, attachLine };
}
