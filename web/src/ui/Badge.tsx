import type { ComponentProps } from "react";

import { cx } from "./cx";
import { statusTones } from "./tones";

export type BadgeTone = "accent" | "neutral" | "ok" | "warn" | "danger";

const soft = (tone: "ok" | "warn" | "danger") => cx(statusTones[tone].fill, statusTones[tone].ink);

const tones: Record<BadgeTone, string> = {
  accent: "bg-accent text-on-accent",
  neutral: "bg-tag-grey-bg text-tag-grey-ink",
  ok: soft("ok"),
  warn: soft("warn"),
  danger: soft("danger"),
};

export interface BadgeProps extends ComponentProps<"span"> {
  tone?: BadgeTone;
}

/** A count or a one-word state: unread items, "Guest", "Offline". */
export function Badge({ tone = "accent", className, ...props }: BadgeProps) {
  return (
    <span
      {...props}
      className={cx(
        "inline-flex h-4.5 min-w-4.5 items-center justify-center rounded-full px-1.5 text-2xs leading-none font-semibold whitespace-nowrap tabular-nums",
        tones[tone],
        className,
      )}
    />
  );
}
