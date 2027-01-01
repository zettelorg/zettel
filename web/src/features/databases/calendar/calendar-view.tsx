import "./calendar.css";

import { ChevronLeft, ChevronRight } from "lucide-react";
import { useCallback, useMemo, useRef, useState } from "react";

import { addDays, today, utcOf } from "@/api/days";
import type { Day, PageId, Property } from "@/api/types";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";
import { Button, IconButton, Select } from "@/ui";

import { focusShown } from "@/lib/focus";
import { useShown } from "../context";
import { ALL } from "../rows/model";
import { useKeptFocus } from "../use-kept-focus";
import { onDay, useOpenedRow } from "../use-new-row";
import { Agenda } from "./agenda";
import { type Entry, shifted } from "./bars";
import { daysIn, firstWeekday, nextSpan, type Span, spanNow } from "./span";
import { Undated } from "./undated";
import { type CarryingDays, useCarryingDays } from "./use-carrying-days";
import { Weeks } from "./weeks";

const monthName = new Intl.DateTimeFormat(undefined, {
  timeZone: "UTC",
  month: "long",
  year: "numeric",
});

/** Which days are shown, and the way to others. */
function Days({ days }: { days: readonly Day[] }) {
  const { span, setSpan } = useShown();
  const [first, last] = [days[0], days.at(-1)];
  const isWeek = span.scale === "week";
  const name =
    isWeek && first !== undefined && last !== undefined
      ? new Intl.DateTimeFormat(undefined, {
          timeZone: "UTC",
          day: "numeric",
          month: "short",
          year: "numeric",
        }).formatRange(utcOf(first), utcOf(last))
      : monthName.format(utcOf(span.day));
  const what = isWeek ? "week" : "month";
  return (
    <div className="flex items-center gap-1 border-t border-line py-2">
      <h2 aria-live="polite" className="mr-auto pl-1 text-base font-semibold">
        {name}
      </h2>
      <IconButton
        icon={ChevronLeft}
        label={`The ${what} before`}
        onClick={() => setSpan(nextSpan(span, -1))}
      />
      <Button variant="ghost" onClick={() => setSpan(spanNow(span.scale))}>
        Today
      </Button>
      <IconButton
        icon={ChevronRight}
        label={`The next ${what}`}
        onClick={() => setSpan(nextSpan(span, 1))}
      />
      <Select<Span["scale"]>
        label="How many days to show"
        hideLabel
        variant="ghost"
        value={span.scale}
        options={[
          { value: "month", label: "Month" },
          { value: "week", label: "Week" },
        ]}
        onValueChange={(scale) => setSpan({ ...span, scale })}
      />
    </div>
  );
}

/** The rows that have a date, with their days. */
function useEntries(date: Property | undefined): readonly Entry[] {
  const { rows } = useShown();
  return useMemo(() => {
    if (date === undefined) return [];
    const ids = [...new Set(rows.sets.flatMap((set) => [...set.ids, ...set.tail]))];
    return ids.flatMap((id): Entry[] => {
      const value = rows.valueOf(id, date.id);
      return value?.kind === "date"
        ? [{ id, first: value.day, last: value.last_day ?? value.day }]
        : [];
    });
  }, [rows, date]);
}

/** A database as a calendar: each row on the days of its date. */
export function CalendarView() {
  const { database, view, span, setSpan, desk, sheet, rows, editable, placeOf } = useShown();
  const make = useOpenedRow();
  const isNarrow = useMediaQuery(NARROW_QUERY);
  const first = useMemo(() => firstWeekday(), []);
  const days = useMemo(() => daysIn(span, first), [span, first]);
  const date = database.columns.find(({ id }) => id === view.date_property);
  const entries = useEntries(date);
  const [wanted, setWanted] = useState<Day | null>(null);
  const grid = useRef<HTMLDivElement>(null);

  const onMoved = useCallback(
    (id: PageId, by: number) => {
      if (date === undefined) return;
      const base = sheet.view().valueOf(id, date.id);
      if (base?.kind !== "date") return;
      const next = {
        kind: "date",
        day: addDays(base.day, by),
        last_day: base.last_day === null ? null : addDays(base.last_day, by),
      } as const;
      void desk.writes.write({ page: id, column: date.id, kind: "date", base, next });
    },
    [desk, sheet, date],
  );
  const pointed = useCarryingDays(onMoved);
  const { now } = pointed;
  const shown = entries.map((entry) => (entry.id === now?.id ? shifted(entry, now.by) : entry));

  const add = (day: Day) => {
    if (date === undefined) return;
    // It has no name yet, and gets one where it is opened.
    make(() => desk.add(sheet, onDay(placeOf(ALL), date, day), ""));
  };
  /** Goes to another day with the keys, and to other weeks if it is not on the screen. */
  const go = (day: Day) => {
    setWanted(day);
    if (!days.includes(day)) setSpan({ ...span, day });
    requestAnimationFrame(() =>
      focusShown(grid.current?.querySelector<HTMLElement>(`[data-day="${day}"]`)),
    );
  };
  /** With the keys an entry goes to any day, and the calendar goes along: what is carried has the keyboard, and is always drawn. */
  const wentAlong = useRef(false);
  const carrying: CarryingDays = {
    ...pointed,
    setNow: (next) => {
      pointed.setNow(next);
      const entry = entries.find(({ id }) => id === next?.id);
      if (entry === undefined || next === null) return;
      const day = addDays(entry.first, next.by);
      if (days.includes(day)) return;
      wentAlong.current = true;
      setSpan({ ...span, day });
    },
    end: (carried) => {
      const entry = entries.find(({ id }) => id === now?.id);
      pointed.end(carried);
      if (!wentAlong.current || entry === undefined) return;
      wentAlong.current = false;
      // Its row can have to be read first in these weeks. The day that it is on is the one to be in meanwhile.
      const day = addDays(entry.first, carried?.by ?? 0);
      setWanted(day);
      if (!days.includes(day)) setSpan({ ...span, day });
    },
  };
  // It is drawn on another day when it is put back, and there can be no room for it on the day that it is on.
  const kept = useKeptFocus(grid, ({ dataset }, box) => {
    const id = dataset["entry"];
    const day = shown.find((entry) => entry.id === id)?.first ?? dataset["more"];
    return (
      box.querySelector<HTMLElement>(`[data-entry="${id ?? ""}"]`) ??
      box.querySelector<HTMLElement>(`[data-day="${day ?? ""}"]`) ??
      box.querySelector<HTMLElement>('[data-day][tabindex="0"]')
    );
  });
  const now_ = today();
  const stop =
    wanted !== null && days.includes(wanted) ? wanted : days.includes(now_) ? now_ : days[0];
  const isCut = rows.sets.some(({ missing }) => missing > 0);
  return (
    <>
      <Days days={days} />
      {date !== undefined && <Undated date={date} />}
      {isNarrow ? (
        <Agenda
          days={days}
          entries={shown}
          chosen={wanted !== null && days.includes(wanted) ? wanted : null}
          onChoose={setWanted}
          onAdd={editable ? add : null}
        />
      ) : (
        <Weeks
          grid={grid}
          kept={kept}
          days={days}
          span={span}
          entries={shown}
          tabStop={stop}
          carrying={carrying}
          onAdd={editable ? add : null}
          onFocused={setWanted}
          onGo={go}
        />
      )}
      {isCut && (
        <p className="py-2 text-xs text-ink-muted">
          There are more than 1,000 rows on these days, and the first 1,000 are shown. A filter or a
          week shows the others.
        </p>
      )}
    </>
  );
}
