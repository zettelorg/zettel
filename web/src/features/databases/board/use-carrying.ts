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
  useRef,
  useState,
  type KeyboardEvent,
} from "react";

import { parseId } from "@/api/boundary";
import { errorMessage } from "@/api/errors";
import type { GroupKey, PageId } from "@/api/types";
import { holdsSeveral, sayValue } from "@/api/values";
import { showToast } from "@/ui";

import { useShown } from "../context";
import { nameOfGroup } from "../group-name";
import type { ShownSet } from "../rows/shown";
import { arrowOf, carried, type CardPlace, placeIn, spotAt } from "./moving";

const CARD = "zettel:card";
const OVER = "zettel:over";

/** A card that is on its way, by the pointer or by the keys. */
export interface Carried {
  id: PageId;
  from: GroupKey;
  to: CardPlace;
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
export function useCarrying(columns: readonly ShownSet[], titleOf: (id: PageId) => string) {
  const { database, view, own, sheet, rows, desk, say } = useShown();
  const [now, setNow] = useState<Carried | null>(null);
  const isOrdered = (own.sorts ?? view.sorts).length === 0;
  const property = database.columns.find(({ id }) => id === view.group_by);
  const nameOf = (set: GroupKey) => {
    const group = columns.find(({ key }) => key === set)?.group;
    return group == null ? "" : nameOfGroup(group, property);
  };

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
    const group = columns.find(({ key }) => key === to.set)?.group ?? null;
    const old = columns.find(({ key }) => key === from)?.group ?? null;
    const was = placeIn(columns, from, id);
    const isSame = to.set === from && (was?.at === to.at || !isOrdered);
    // As long as it is carried, it looks as it did when it was taken: in its column, and with the others that it has there.
    const seen =
      property !== undefined && holdsSeveral[property.kind]
        ? sayValue(rows.valueOf(id, property.id))
        : (old?.value ?? "");
    end();
    if (isSame || property === undefined || group === null) return;
    say(`${titleOf(id)} is in ${nameOf(to.set)} now.`);
    desk
      .move(sheet, id, {
        set: to.set,
        to: { property, group, seen },
        from: old,
        spot: spotAt(columns, to, id),
        isOrdered,
      })
      .catch((error: unknown) =>
        showToast({
          title: `“${titleOf(id)}” was not moved`,
          description: errorMessage(error),
          tone: "danger",
        }),
      );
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
  const over = (data: Data): CardPlace | null => {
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
        canMonitor: ({ source }) => CARD in source.data,
        onDragStart: ({ source }) => onStart(source.data),
        onDrag: ({ location }) => onMove(location.current.dropTargets[0]?.data),
        onDrop: ({ location }) => onDrop(location.current.dropTargets[0]?.data),
      }),
    [],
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
  const attachCard = useCallback((element: HTMLElement, set: GroupKey, id: PageId) => {
    const data = `${set}|${id}`;
    return combine(
      draggable({ element, getInitialData: () => ({ [CARD]: data }) }),
      dropTargetForElements({
        element,
        canDrop: ({ source }) => CARD in source.data,
        getData: ({ input }) => {
          const box = element.getBoundingClientRect();
          const half = input.clientY > box.top + box.height / 2 ? "below" : "above";
          return { [OVER]: `${data}|${half}` };
        },
      }),
    );
  }, []);
  const attachColumn = useCallback(
    (element: HTMLElement, set: GroupKey) =>
      dropTargetForElements({
        element,
        canDrop: ({ source }) => CARD in source.data,
        getData: () => ({ [OVER]: `${set}||` }),
      }),
    [],
  );
  return { now, onKeyDown, attachCard, attachColumn };
}

export type Carrying = ReturnType<typeof useCarrying>;
