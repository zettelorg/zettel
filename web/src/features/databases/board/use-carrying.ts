import { combine } from "@atlaskit/pragmatic-drag-and-drop/combine";
import {
  draggable,
  dropTargetForElements,
  monitorForElements,
} from "@atlaskit/pragmatic-drag-and-drop/element/adapter";
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";

import { parseId } from "@/api/boundary";
import type { GroupKey, PageId } from "@/api/types";

import { useShown } from "../context";
import type { ShownSet } from "../rows/shown";
import { placeIn, type RowPlace, spotAt } from "../rows/place";
import { usePut } from "../use-put";
import { arrowOf, carried } from "./moving";

/** The name of the board that a card is carried on: there can be several on the screen. */
const BOARD = "zettel:board";
const CARD = "zettel:card";
const OVER = "zettel:over";

/** A card that is on its way, by the pointer or by the keys. */
export interface Carried {
  id: PageId;
  from: GroupKey;
  to: RowPlace;
  by: "pointer" | "keys";
}

/** What the reader of a screen is told of a card. */
export const HOW =
  "Press Enter to open it. Press Space to pick it up, the arrow keys to carry it, Space again to put it down, and Escape to put it back.";

type Data = Record<string | symbol, unknown>;

/**
 * Cards that go from one column to another, with the pointer or with the keys. While a card is carried nothing else on the
 * board moves: what others change meanwhile is there when it is put down. Then one request says where it is, and what it
 * is worth there.
 */
export function useCarrying(columns: readonly ShownSet[]) {
  const { sheet, say } = useShown();
  const board = useId();
  const [now, setNow] = useState<Carried | null>(null);
  const { put, nameOf, titleOf, isOrdered } = usePut();

  const begin = (id: PageId, from: GroupKey, by: Carried["by"]): boolean => {
    const to = placeIn(columns, from, id);
    if (to === null) return false;
    sheet.freeze(true);
    setNow({ id, from, to, by });
    return true;
  };
  const end = () => {
    setNow(null);
    sheet.freeze(false);
  };
  const drop = ({ id, from, to }: Carried) => {
    end();
    // Without an order by hand the column alone is another one, or nothing is.
    if (!isOrdered && to.set === from) return;
    put({ id, from, set: to.set, spot: spotAt(columns, to, id), sets: columns });
  };

  const onKeyDown = (event: KeyboardEvent, id: PageId, set: GroupKey) => {
    const held = now?.by === "keys" ? now : null;
    if (held === null) {
      if (event.key !== " ") return;
      event.preventDefault();
      if (begin(id, set, "keys")) say(`${titleOf(id)} is picked up, in ${nameOf(set)}.`);
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (event.key === " " || event.key === "Enter") drop(held);
    else if (event.key === "Escape" || event.key === "Tab") {
      end();
      say(`${titleOf(id)} is back where it was.`);
    }
    const arrow = arrowOf(event.key);
    if (arrow === undefined) return;
    const to = carried(columns, held.to, arrow, id, isOrdered);
    setNow({ ...held, to });
    say(`${nameOf(to.set)}, ${isOrdered ? `place ${to.at + 1}` : "in its order"}.`);
  };

  // ── The pointer ──────────────────────────────────────────────────────────────────────────────────
  const over = (data: Data): RowPlace | null => {
    const place = data[OVER];
    if (typeof place !== "string") return null;
    const [set = "", card = "", half = ""] = place.split("|");
    if (card === "") {
      const last = columns.find(({ key }) => key === set)?.ids ?? [];
      return { set, at: last.filter((id) => id !== now?.id).length };
    }
    const ids = columns.find(({ key }) => key === set)?.ids.filter((id) => id !== now?.id) ?? [];
    const at = ids.findIndex((id) => id === card);
    return at < 0 ? (now?.to ?? null) : { set, at: at + (half === "below" ? 1 : 0) };
  };
  const onStart = useEffectEvent((data: Data) => {
    const [from = "", raw] = String(data[CARD]).split("|");
    const id = parseId("PageId", raw);
    if (id !== null) begin(id, from, "pointer");
  });
  const onMove = useEffectEvent((data: Data | undefined) => {
    if (now === null || data === undefined) return;
    const to = over(data);
    if (to === null || (to.set === now.to.set && to.at === now.to.at)) return;
    setNow({ ...now, to: isOrdered ? to : { ...to, at: 0 } });
  });
  const onDrop = useEffectEvent((data: Data | undefined) => {
    if (now === null) return;
    const to = data === undefined ? null : over(data);
    if (to === null) end();
    else drop({ ...now, to: isOrdered ? to : { ...to, at: 0 } });
  });
  useEffect(
    () =>
      monitorForElements({
        canMonitor: ({ source }) => source.data[BOARD] === board,
        onDragStart: ({ source }) => onStart(source.data),
        onDrag: ({ location }) => onMove(location.current.dropTargets[0]?.data),
        onDrop: ({ location }) => onDrop(location.current.dropTargets[0]?.data),
      }),
    [board],
  );
  const isCarrying = now !== null;
  const held = useRef(isCarrying);
  useEffect(() => {
    held.current = isCarrying;
  }, [isCarrying]);
  useEffect(
    () => () => {
      if (held.current) sheet.freeze(false);
    },
    [sheet],
  );

  /** Makes a card something to carry, and to put others beside. Returns how to undo that. */
  const attachCard = useCallback(
    (element: HTMLElement, set: GroupKey, id: PageId) => {
      const data = `${set}|${id}`;
      return combine(
        draggable({ element, getInitialData: () => ({ [BOARD]: board, [CARD]: data }) }),
        dropTargetForElements({
          element,
          canDrop: ({ source }) => source.data[BOARD] === board,
          getData: ({ input }) => {
            const box = element.getBoundingClientRect();
            const half = input.clientY > box.top + box.height / 2 ? "below" : "above";
            return { [OVER]: `${data}|${half}` };
          },
        }),
      );
    },
    [board],
  );
  const attachColumn = useCallback(
    (element: HTMLElement, set: GroupKey) =>
      dropTargetForElements({
        element,
        canDrop: ({ source }) => source.data[BOARD] === board,
        getData: () => ({ [OVER]: `${set}||` }),
      }),
    [board],
  );
  return { now, onKeyDown, attachCard, attachColumn };
}

export type Carrying = ReturnType<typeof useCarrying>;
