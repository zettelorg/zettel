import { useState, type RefObject } from "react";

import { addDays, addMonths, today, utcOf } from "@/api/days";
import type { Day } from "@/api/types";

import { atLeastLevel } from "@/features/sharing";
import { focusShown } from "@/lib/focus";
import { useShown } from "../context";
import { type Bar, barsOf, type Entry, weeksOf } from "./bars";
import { DayCell } from "./day-cell";
import { EntryBar, LANE, UNDER_DATE } from "./entry";
import type { Span } from "./span";
import type { useKeptFocus } from "../use-kept-focus";
import type { CarryingDays } from "./use-carrying-days";

const weekday = new Intl.DateTimeFormat(undefined, { timeZone: "UTC", weekday: "short" });
const weekdayLong = new Intl.DateTimeFormat(undefined, { timeZone: "UTC", weekday: "long" });

/** How many rows a day of a month has room for. A week has room for all. */
const LANES = 3;

const HOW =
  "Press Enter to open it. Press Space to pick it up, the arrow keys to carry it to another day, Space again to put it down, and Escape to put it back.";

const arrows: Partial<Record<string, (day: Day) => Day>> = {
  ArrowLeft: (day) => addDays(day, -1),
  ArrowRight: (day) => addDays(day, 1),
  ArrowUp: (day) => addDays(day, -7),
  ArrowDown: (day) => addDays(day, 7),
  PageUp: (day) => addMonths(day, -1),
  PageDown: (day) => addMonths(day, 1),
};

export interface WeeksProps {
  grid: RefObject<HTMLDivElement | null>;
  kept: ReturnType<typeof useKeptFocus>;
  days: readonly Day[];
  span: Span;
  entries: readonly Entry[];
  tabStop: Day | undefined;
  carrying: CarryingDays;
  onAdd: ((day: Day) => void) | null;
  onFocused: (day: Day) => void;
  onGo: (day: Day) => void;
}

const isOn = ({ from, days }: Bar, at: number) => from <= at && at < from + days;

/** The next thing in a day for the arrows, and the day itself for Escape. */
function goIn(element: HTMLElement, key: "ArrowUp" | "ArrowDown" | "Escape"): void {
  const cell = element.closest<HTMLElement>("[data-day]");
  if (cell === null) return;
  const all = [...cell.querySelectorAll<HTMLElement>("[data-entry], [data-more], [data-add]")];
  const at = all.indexOf(element) + (key === "ArrowDown" ? 1 : -1);
  focusShown(key === "Escape" ? cell : (all[at] ?? cell));
}

interface WeekProps extends Omit<WeeksProps, "grid" | "kept" | "days"> {
  week: readonly Day[];
  isOpen: boolean;
  onOpen: (day: Day) => void;
}

/** What is on a day beside its bars. A day of a month has room for a few, and one of a week for all. */
function Week({
  week,
  isOpen,
  onOpen,
  span,
  entries,
  tabStop,
  carrying,
  onAdd,
  onFocused,
  onGo,
}: WeekProps) {
  const { editable, rows } = useShown();
  const bars = barsOf(week, entries, carrying.now?.id);
  const byId = new Map(entries.map((entry) => [entry.id, entry]));
  const lanes = isOpen ? Math.max(LANES, ...bars.map(({ lane }) => lane + 1)) : LANES;
  const isWeek = span.scale === "week";
  const height = UNDER_DATE + lanes * LANE + (isOpen ? 8 : 18) + (isWeek ? 220 : 0);
  const month = span.day.slice(0, 7);
  const barAt = (bar: Bar) => {
    const entry = byId.get(bar.id);
    if (entry === undefined || bar.lane >= lanes) return null;
    return (
      <EntryBar
        key={bar.id}
        bar={bar}
        days={week.slice(bar.from, bar.from + bar.days)}
        first={entry.first}
        last={entry.last}
        mayMove={editable && atLeastLevel(rows.rowOf(bar.id)?.level ?? "view", "edit")}
        carrying={carrying}
        onGo={(key) => {
          const { activeElement } = document;
          if (activeElement instanceof HTMLElement) goIn(activeElement, key);
        }}
      />
    );
  };
  return (
    <div role="row" className="db-week">
      {week.map((day, at) => {
        const on = bars.filter((bar) => isOn(bar, at));
        return (
          <DayCell
            key={day}
            day={day}
            isToday={day === today()}
            isOutside={!isWeek && !day.startsWith(month)}
            isTabStop={day === tabStop}
            count={on.length}
            more={on.filter(({ lane }) => lane >= lanes).length}
            height={height}
            onAdd={onAdd === null ? null : () => onAdd(day)}
            onMore={() => onOpen(day)}
            onFocus={() => onFocused(day)}
            onArrow={(key) => {
              const next = arrows[key]?.(day);
              if (next !== undefined) onGo(next);
            }}
            carrying={carrying}
          >
            {bars.filter(({ from }) => from === at).map(barAt)}
          </DayCell>
        );
      })}
    </div>
  );
}

/** The days of a month or of a week, as a grid with a row for each week. */
export function Weeks({ grid, kept, days, ...rest }: WeeksProps) {
  const { database } = useShown();
  // A day of which somebody wants to see everything makes its week as high as that takes.
  const [opened, setOpened] = useState<Day | null>(null);
  return (
    <>
      <p id="calendar-how" hidden>
        {HOW}
      </p>
      <div
        ref={grid}
        {...kept}
        role="grid"
        tabIndex={-1}
        aria-label={database.title || "Untitled"}
        className="rounded-md border border-line outline-none"
      >
        <div role="row" className="db-week border-b border-line">
          {days.slice(0, 7).map((day) => (
            <div
              key={day}
              role="columnheader"
              aria-label={weekdayLong.format(utcOf(day))}
              className="px-2 py-1 text-xs text-ink-muted"
            >
              {weekday.format(utcOf(day))}
            </div>
          ))}
        </div>
        {weeksOf(days).map((week) => (
          <Week
            key={week[0]}
            week={week}
            isOpen={rest.span.scale === "week" || (opened !== null && week.includes(opened))}
            onOpen={setOpened}
            {...rest}
          />
        ))}
      </div>
    </>
  );
}
