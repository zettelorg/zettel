import { useState } from "react";

import { timestamp } from "@/api/boundary";
import type { Timestamp } from "@/api/types";
import { fromNow } from "@/lib/from-now";

export { fromNow };

const dates = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
const moments = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
const day = 24 * 60 * 60;

export function formatDate(at: Timestamp): string {
  return dates.format(new Date(at));
}

export function formatMoment(at: Timestamp): string {
  return moments.format(new Date(at));
}

/**
 * The clock when the screen was drawn, in the server's form. It does not tick: what it is compared
 * with is days away, and a list that changed under the reader would be worse than a stale minute.
 */
export function useNow(): Timestamp {
  const [now] = useState(() => timestamp(new Date()));
  return now;
}

/** The moment `days` after `from`, to compare other times with. */
export function daysAfter(from: Timestamp, days: number): Timestamp {
  return timestamp(new Date(Date.parse(from) + days * day * 1000));
}

export type TimeForm = "date" | "moment" | "relative";

const absolute: Record<Exclude<TimeForm, "relative">, (at: Timestamp) => string> = {
  date: formatDate,
  moment: formatMoment,
};

export interface WhenProps {
  at: Timestamp;
  /** A day, a day with the time, or the distance from now with the exact moment as its title. */
  form: TimeForm;
  className?: string;
}

/** The distance from now. Apart from `When`, so that only this form holds a clock. */
function Distance({ at }: { at: Timestamp }) {
  return fromNow(at, useNow());
}

/** A point in time for people, with the exact moment for programs and for whoever hovers. */
export function When({ at, form, className }: WhenProps) {
  return (
    <time dateTime={at} title={formatMoment(at)} className={className}>
      {form === "relative" ? <Distance at={at} /> : absolute[form](at)}
    </time>
  );
}
