/** Numbers, sizes and times as the import screens say them. */

const numbers = new Intl.NumberFormat();

/** A number with its digits grouped, as the reader's language does it. */
export const counted = (n: number): string => numbers.format(n);

/** "1 note", "4,212 notes". */
export const many = (n: number, one: string, more: string): string =>
  `${counted(n)} ${n === 1 ? one : more}`;

const KB = 1000;
const MB = 1000 * KB;
const GB = 1000 * MB;

/** Rounded down, so that a part is never shown as the whole. */
const floored = (value: number, digits: number): string => {
  const scale = 10 ** digits;
  return (Math.floor(value * scale) / scale).toFixed(digits);
};

/** The size of a file, in the units of a file manager: "312 MB", "2.0 GB". */
export function bytes(n: number): string {
  if (n >= GB) return `${floored(n / GB, 1)} GB`;
  if (n >= MB) return `${floored(n / MB, 0)} MB`;
  // The smallest file is still something.
  return `${n > 0 ? Math.max(1, Math.floor(n / KB)) : 0} kB`;
}

const MINUTE = 60;
const HOUR = 60 * MINUTE;

/** How long something still takes, as roughly as it is known. */
export function timeLeft(seconds: number): string {
  if (seconds < MINUTE) return "less than a minute";
  if (seconds < HOUR) return `about ${many(Math.ceil(seconds / MINUTE), "minute", "minutes")}`;
  return `about ${many(Math.round(seconds / HOUR), "hour", "hours")}`;
}

/** How many bytes had gone at a moment, in milliseconds. */
export interface Sample {
  at: number;
  sent: number;
}

/** How far back the speed is measured. */
export const WINDOW_MS = 10_000;
/** With less than this, a speed would be a guess. */
const AT_LEAST_MS = 5_000;

/** What can be said about the rest of an upload. */
export type Estimate =
  /** Too early to say. */
  | { is: "measuring" }
  | { is: "moving"; perSecond: number; seconds: number }
  /** Nothing has gone through for the whole time that is looked at. */
  | { is: "stalled" }
  /** Every byte has gone. The server has not answered yet. */
  | { is: "sent" };

/** From the samples of the last seconds, oldest first, and the size of the file. */
export function estimate(samples: readonly Sample[], size: number): Estimate {
  const [first, last] = [samples[0], samples.at(-1)];
  if (first === undefined || last === undefined) return { is: "measuring" };
  if (last.sent >= size) return { is: "sent" };
  const elapsed = last.at - first.at;
  if (elapsed < AT_LEAST_MS) return { is: "measuring" };
  const perSecond = ((last.sent - first.sent) * 1000) / elapsed;
  if (perSecond <= 0) return { is: "stalled" };
  return { is: "moving", perSecond, seconds: Math.ceil((size - last.sent) / perSecond) };
}
