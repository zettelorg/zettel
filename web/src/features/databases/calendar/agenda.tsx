import { Plus } from "lucide-react";

import { utcOf } from "@/api/days";
import type { Day } from "@/api/types";
import { daysText, TITLE, valueText } from "@/features/properties";
import { Icon } from "@/ui";

import { useShown } from "../context";
import type { Entry } from "./bars";

const dayName = new Intl.DateTimeFormat(undefined, {
  timeZone: "UTC",
  weekday: "long",
  day: "numeric",
  month: "long",
});

export interface AgendaProps {
  days: readonly Day[];
  entries: readonly Entry[];
  onAdd: ((day: Day) => void) | null;
}

/**
 * The calendar where a month has no room for its days beside each other: those with something on them, one below the other.
 * Here a row gets another day where it is opened.
 */
export function Agenda({ days, entries, onAdd }: AgendaProps) {
  const { rows, onOpen } = useShown();
  const used = days.flatMap((day) => {
    const those = entries.filter(({ first, last }) => first <= day && day <= last);
    return those.length === 0 ? [] : [{ day, those }];
  });
  if (used.length === 0) {
    return <p className="py-6 text-center text-sm text-ink-muted">Nothing is on these days.</p>;
  }
  return (
    <ul className="divide-y divide-line">
      {used.map(({ day, those }) => (
        <li key={day} className="py-2">
          <div className="flex items-center justify-between">
            <h3 className="text-xs font-semibold text-ink-muted">{dayName.format(utcOf(day))}</h3>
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
                    <span className="shrink-0 text-xs text-ink-muted">{daysText(first, last)}</span>
                  )}
                </button>
              </li>
            ))}
          </ul>
        </li>
      ))}
    </ul>
  );
}
