import { Plus } from "lucide-react";

import { today, utcOf } from "@/api/days";
import type { Day } from "@/api/types";
import { daysText, TITLE, valueText } from "@/features/properties";
import { cx, Icon } from "@/ui";

import { useShown } from "../context";
import { type Entry, weeksOf } from "./bars";

const dayName = new Intl.DateTimeFormat(undefined, {
  timeZone: "UTC",
  weekday: "long",
  day: "numeric",
  month: "long",
});
const letter = new Intl.DateTimeFormat(undefined, { timeZone: "UTC", weekday: "narrow" });
const number = new Intl.DateTimeFormat(undefined, { timeZone: "UTC", day: "numeric" });

export interface AgendaProps {
  days: readonly Day[];
  entries: readonly Entry[];
  /** The day that is chosen: it is listed also when nothing is on it. */
  chosen: Day | null;
  onChoose: (day: Day) => void;
  onAdd: ((day: Day) => void) | null;
}

/** The days beside each other, small: which of them have something on them, which is today, and a press to choose one. */
function Strip({ days, entries, chosen, onChoose }: Omit<AgendaProps, "onAdd">) {
  return (
    <div className="border-b border-line pb-2">
      <div aria-hidden="true" className="db-week text-center text-2xs text-ink-muted">
        {days.slice(0, 7).map((day) => (
          <span key={day}>{letter.format(utcOf(day))}</span>
        ))}
      </div>
      {weeksOf(days).map((week) => (
        <div key={week[0]} className="db-week">
          {week.map((day) => {
            const count = entries.filter(({ first, last }) => first <= day && day <= last).length;
            const rows = count === 0 ? "" : count === 1 ? ", 1 row" : `, ${count} rows`;
            return (
              <button
                key={day}
                type="button"
                aria-label={`${dayName.format(utcOf(day))}${rows}`}
                aria-current={day === today() ? "date" : undefined}
                aria-pressed={day === chosen}
                onClick={() => onChoose(day)}
                className="db-small-day"
              >
                <span>{number.format(utcOf(day))}</span>
                <span aria-hidden="true" className={cx("db-dot", count === 0 && "invisible")} />
              </button>
            );
          })}
        </div>
      ))}
    </div>
  );
}

/**
 * The calendar where a month has no room for what is on its days: the days are small, and below them are those with something on
 * them, one below the other. Here a row gets another day where it is opened.
 */
export function Agenda({ days, entries, chosen, onChoose, onAdd }: AgendaProps) {
  const { rows, onOpen } = useShown();
  const used = days.flatMap((day) => {
    const those = entries.filter(({ first, last }) => first <= day && day <= last);
    return those.length === 0 && day !== chosen ? [] : [{ day, those }];
  });
  // The one that was chosen comes first: it is what somebody asked for.
  const listed = [
    ...used.filter(({ day }) => day === chosen),
    ...used.filter(({ day }) => day !== chosen),
  ];
  return (
    <>
      <Strip days={days} entries={entries} chosen={chosen} onChoose={onChoose} />
      {listed.length === 0 && (
        <p className="py-6 text-center text-sm text-ink-muted">Nothing is on these days.</p>
      )}
      <ul className="divide-y divide-line">
        {listed.map(({ day, those }) => (
          <li key={day} className="py-2">
            <div className="flex items-center justify-between">
              <h3 className="text-xs font-semibold text-ink-muted">
                {dayName.format(utcOf(day))}
                {day === today() && <span className="text-accent-text"> (today)</span>}
              </h3>
              {onAdd !== null && (
                <button
                  type="button"
                  aria-label={`New row on ${dayName.format(utcOf(day))}`}
                  onClick={() => onAdd(day)}
                  className="grid size-control place-items-center rounded-sm text-ink-muted hover:bg-hover"
                >
                  <Icon icon={Plus} />
                </button>
              )}
            </div>
            {those.length === 0 && (
              <p className="py-1 text-sm text-ink-muted">Nothing is on this day.</p>
            )}
            <ul>
              {those.map(({ id, first, last }) => (
                <li key={id}>
                  <button
                    type="button"
                    onClick={() => onOpen(id)}
                    className="flex min-h-row w-full items-baseline gap-2 rounded-sm px-1.5 py-2 text-left text-base hover:bg-hover"
                  >
                    <bdi className="min-w-0 flex-1 wrap-anywhere">
                      {valueText(rows.valueOf(id, TITLE)) || "Untitled"}
                    </bdi>
                    {first !== last && (
                      <span className="shrink-0 text-xs text-ink-muted">
                        {daysText(first, last)}
                      </span>
                    )}
                  </button>
                </li>
              ))}
            </ul>
          </li>
        ))}
      </ul>
    </>
  );
}
