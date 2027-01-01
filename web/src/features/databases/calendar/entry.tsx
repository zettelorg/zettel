import { useEffect, useRef, type KeyboardEvent } from "react";

import type { Day } from "@/api/types";
import { daysText, TITLE, valueText } from "@/features/properties";

import { focusShown } from "@/lib/focus";
import { useShown } from "../context";
import type { Bar } from "./bars";
import type { CarryingDays } from "./use-carrying-days";

/** How high a bar is, with the hair below it, and how far down the first one begins. */
export const LANE = 24;
export const UNDER_DATE = 30;

const steps: Partial<Record<string, number>> = {
  ArrowLeft: -1,
  ArrowRight: 1,
  ArrowUp: -7,
  ArrowDown: 7,
};

export interface EntryProps {
  bar: Bar;
  /** The days of its week that it lies on. */
  days: readonly Day[];
  first: Day;
  last: Day;
  mayMove: boolean;
  carrying: CarryingDays;
  /** Up or down among what is on the day, or back to the day itself. */
  onGo: (key: "ArrowUp" | "ArrowDown" | "Escape") => void;
}

/** A row on its days: a bar that opens it, and that can be carried to another day. */
export function EntryBar({ bar, days, first, last, mayMove, carrying, onGo }: EntryProps) {
  const { rows, onOpen, say } = useShown();
  const { now, setNow, begin, end, attachEntry } = carrying;
  const { id, lane, goesBefore, goesAfter } = bar;
  const box = useRef<HTMLButtonElement>(null);
  const title = valueText(rows.valueOf(id, TITLE)) || "Untitled";
  const isCarried = now?.id === id;
  const isHeld = isCarried && now.how === "keys";
  const when = daysText(first, first === last ? null : last);
  useEffect(() => {
    if (box.current === null || !mayMove) return undefined;
    return attachEntry(box.current, id, days);
  }, [attachEntry, mayMove, id, days]);
  // It is drawn on another day as it is carried, and keeps the keyboard. Of one in several weeks, the first bar has it.
  useEffect(() => {
    if (isHeld && !goesBefore) focusShown(box.current);
  }, [isHeld, goesBefore, first]);

  const carry = (event: KeyboardEvent, carried: NonNullable<typeof now>) => {
    event.preventDefault();
    event.stopPropagation();
    const step = steps[event.key];
    if (step !== undefined) setNow({ ...carried, by: carried.by + step });
    else if (event.key === " " || event.key === "Enter") {
      end(carried);
      say(`${title} is on ${when} now.`);
    } else if (event.key === "Escape" || event.key === "Tab") {
      end(null);
      say(`${title} is back where it was.`);
    }
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (isHeld) {
      carry(event, now);
      return;
    }
    const { key } = event;
    if (key === " " && mayMove) {
      begin(id, "keys");
      say(`${title} is picked up, on ${when}.`);
    } else if (key === "ArrowUp" || key === "ArrowDown" || key === "Escape") onGo(key);
    else return;
    event.preventDefault();
    event.stopPropagation();
  };
  return (
    <button
      ref={box}
      type="button"
      tabIndex={-1}
      data-entry={id}
      aria-label={`${title}, ${when}`}
      aria-describedby={mayMove ? "calendar-how" : undefined}
      aria-pressed={isHeld || undefined}
      onKeyDown={onKeyDown}
      onClick={(event) => {
        event.stopPropagation();
        if (now === null) onOpen(id);
      }}
      style={{
        top: UNDER_DATE + lane * LANE,
        height: LANE - 3,
        width: `calc(${bar.days * 100}% + ${bar.days - 1}px - ${goesAfter ? 3 : 6}px)`,
      }}
      data-before={goesBefore || undefined}
      data-after={goesAfter || undefined}
      data-carried={isCarried || undefined}
      className="db-bar"
    >
      {rows.rowOf(id)?.icon != null && <span aria-hidden="true">{rows.rowOf(id)?.icon}</span>}
      <bdi className="truncate">{title}</bdi>
    </button>
  );
}
