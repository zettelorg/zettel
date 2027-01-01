import { Plus } from "lucide-react";
import { useEffect, useRef, type KeyboardEvent, type ReactNode } from "react";

import { utcOf } from "@/api/days";
import type { Day } from "@/api/types";
import { Icon } from "@/ui";

import { focusShown } from "@/lib/focus";
import type { CarryingDays } from "./use-carrying-days";

const long = new Intl.DateTimeFormat(undefined, { timeZone: "UTC", dateStyle: "full" });
const short = new Intl.DateTimeFormat(undefined, { timeZone: "UTC", day: "numeric" });
const withMonth = new Intl.DateTimeFormat(undefined, {
  timeZone: "UTC",
  day: "numeric",
  month: "short",
});

export interface DayCellProps {
  day: Day;
  isToday: boolean;
  /** Of the month before or after the one that is shown. */
  isOutside: boolean;
  isTabStop: boolean;
  /** How many rows are on the day. */
  count: number;
  /** Of these, how many there is no room for. */
  more: number;
  height: number;
  /** `null` for somebody who may not make rows. */
  onAdd: (() => void) | null;
  onMore: () => void;
  onFocus: () => void;
  onArrow: (key: string) => void;
  carrying: CarryingDays;
  /** The bars that begin on the day, or go on on it from the week before. */
  children: ReactNode;
}

/** The first thing in a day that the keyboard can go into. */
const firstIn = (cell: HTMLElement) => cell.querySelector<HTMLElement>("[data-entry], [data-add]");

/** One day of a calendar. The arrows go from day to day, and Enter goes into one, or makes a row on an empty one. */
export function DayCell(props: DayCellProps) {
  const { day, isToday, isOutside, isTabStop, count, more, height, carrying, children } = props;
  const { onAdd, onMore, onFocus, onArrow } = props;
  const box = useRef<HTMLDivElement>(null);
  const { attachDay } = carrying;
  useEffect(
    () => (box.current === null ? undefined : attachDay(box.current, day)),
    [attachDay, day],
  );
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.target !== event.currentTarget) return;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      if (count === 0) onAdd?.();
      else focusShown(firstIn(event.currentTarget));
    } else if (event.key.startsWith("Arrow") || event.key.startsWith("Page")) {
      event.preventDefault();
      onArrow(event.key);
    }
  };
  const at = utcOf(day);
  const text = day.endsWith("-01") ? withMonth.format(at) : short.format(at);
  return (
    <div
      ref={box}
      role="gridcell"
      data-day={day}
      tabIndex={isTabStop ? 0 : -1}
      aria-current={isToday ? "date" : undefined}
      onFocus={(event) => {
        if (event.target === event.currentTarget) onFocus();
      }}
      onKeyDown={onKeyDown}
      style={{ minHeight: height }}
      data-outside={isOutside || undefined}
      className="db-day"
    >
      <span className="sr-only">
        {long.format(at)}, {count === 1 ? "1 row" : `${count} rows`}
      </span>
      <span aria-hidden="true" className="db-date">
        {text}
      </span>
      {children}
      {more > 0 && (
        <button type="button" data-more={day} tabIndex={-1} onClick={onMore} className="db-more">
          {more} more
        </button>
      )}
      {onAdd !== null && (
        <button
          type="button"
          data-add
          tabIndex={-1}
          aria-label={`New row on ${long.format(at)}`}
          onClick={onAdd}
          className="db-add db-offer"
        >
          <Icon icon={Plus} size="sm" />
        </button>
      )}
    </div>
  );
}
