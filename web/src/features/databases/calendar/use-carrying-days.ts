import { combine } from "@atlaskit/pragmatic-drag-and-drop/combine";
import {
  draggable,
  dropTargetForElements,
  monitorForElements,
} from "@atlaskit/pragmatic-drag-and-drop/element/adapter";
import { useCallback, useEffect, useEffectEvent, useId, useRef, useState } from "react";

import { parseId } from "@/api/boundary";
import { daysBetween, readDay } from "@/api/days";
import type { Day, PageId } from "@/api/types";

import { useShown } from "../context";

/** The name of the calendar that an entry is carried in: there can be several on the screen. */
const CALENDAR = "zettel:calendar";
const ENTRY = "zettel:entry";
const DAY = "zettel:day";

const textOf = (value: unknown): string => (typeof value === "string" ? value : "");

/** An entry that is on its way to another day. */
export interface CarriedDays {
  id: PageId;
  /** How many days later, or earlier, it would be. */
  by: number;
  how: "pointer" | "keys";
}

/** Entries that are dragged to another day. While one is, nothing else in the calendar moves. */
export function useCarryingDays(onMoved: (id: PageId, by: number) => void) {
  const { sheet } = useShown();
  const calendar = useId();
  const [now, setNow] = useState<CarriedDays | null>(null);
  const begin = useCallback(
    (id: PageId, how: CarriedDays["how"]) => {
      sheet.freeze(true);
      setNow({ id, by: 0, how });
    },
    [sheet],
  );
  const end = useCallback(
    (carried: CarriedDays | null) => {
      setNow(null);
      // What the calendar knows of it now can be gone with other weeks as soon as it moves again.
      if (carried !== null && carried.by !== 0) onMoved(carried.id, carried.by);
      sheet.freeze(false);
    },
    [sheet, onMoved],
  );

  /** The day under the pointer when the entry was taken: it goes to the day where it is let go. */
  const from = useRef<Day | null>(null);
  const byTo = (data: Record<string | symbol, unknown> | undefined): number | null => {
    const day = readDay(textOf(data?.[DAY]));
    return day === null || from.current === null ? null : daysBetween(from.current, day);
  };
  const onStart = useEffectEvent((raw: unknown, day: unknown) => {
    const id = parseId("PageId", textOf(raw));
    from.current = readDay(textOf(day));
    if (id !== null) begin(id, "pointer");
  });
  const onDrag = useEffectEvent((data: Record<string | symbol, unknown> | undefined) => {
    const by = byTo(data);
    if (now !== null && by !== null && by !== now.by) setNow({ ...now, by });
  });
  const onDrop = useEffectEvent((data: Record<string | symbol, unknown> | undefined) => {
    const by = byTo(data);
    end(now === null || by === null ? null : { ...now, by });
  });
  useEffect(
    () =>
      monitorForElements({
        canMonitor: ({ source }) => source.data[CALENDAR] === calendar,
        onDragStart: ({ source }) => onStart(source.data[ENTRY], source.data[DAY]),
        onDrag: ({ location }) => onDrag(location.current.dropTargets[0]?.data),
        onDrop: ({ location }) => onDrop(location.current.dropTargets[0]?.data),
      }),
    [calendar],
  );
  useEffect(() => () => sheet.freeze(false), [sheet]);

  /** `days` are those that the bar lies on, from its left end. */
  const attachEntry = useCallback(
    (element: HTMLElement, id: PageId, days: readonly Day[]) =>
      draggable({
        element,
        getInitialData: ({ input }) => {
          const box = element.getBoundingClientRect();
          const part = (input.clientX - box.left) / Math.max(1, box.width);
          const at = Math.min(days.length - 1, Math.max(0, Math.floor(part * days.length)));
          return { [CALENDAR]: calendar, [ENTRY]: id, [DAY]: days[at] };
        },
      }),
    [calendar],
  );
  const attachDay = useCallback(
    (element: HTMLElement, day: Day) =>
      combine(
        dropTargetForElements({
          element,
          canDrop: ({ source }) => source.data[CALENDAR] === calendar,
          getData: () => ({ [DAY]: day }),
        }),
      ),
    [calendar],
  );
  const carry = (next: CarriedDays | null) => setNow(next);
  return { now, setNow: carry, begin, end, attachEntry, attachDay };
}

export type CarryingDays = ReturnType<typeof useCarryingDays>;
