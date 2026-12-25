import type { ComponentProps } from "react";

import { cx } from "./cx";

export type BadgeTone = "accent" | "neutral" | "ok" | "warn" | "danger";

const tones: Record<BadgeTone, string> = {
  accent: "bg-accent text-on-accent",
  neutral: "bg-tag-grey-bg text-tag-grey-ink",
  ok: "bg-ok-soft text-ok",
  warn: "bg-warn-soft text-warn",
  danger: "bg-danger-soft text-danger",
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
