import { CircleAlert, CircleCheck, Info, TriangleAlert, type LucideIcon } from "lucide-react";
import { useId, type ReactNode } from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";

export type CalloutTone = "neutral" | "ok" | "warn" | "danger";

const tones: Record<CalloutTone, { icon: LucideIcon; fill: string; ink: string }> = {
  neutral: { icon: Info, fill: "bg-sunken", ink: "text-ink-muted" },
  ok: { icon: CircleCheck, fill: "bg-ok-soft", ink: "text-ok" },
  warn: { icon: TriangleAlert, fill: "bg-warn-soft", ink: "text-warn" },
  danger: { icon: CircleAlert, fill: "bg-danger-soft", ink: "text-danger" },
};

export interface CalloutProps {
  tone?: CalloutTone;
  title?: string;
  children?: ReactNode;
  /** One action, usually a small `Button`. */
  action?: ReactNode;
  className?: string;
}

/**
 * Something to know before going on: "This link is shown only once." It is part of the page and is
 * not announced. A failed form uses `FormError`, and something that just happened a toast.
 */
export function Callout({ tone = "neutral", title, children, action, className }: CalloutProps) {
  const titleId = useId();
  const { icon, fill, ink } = tones[tone];
  return (
    <div
      role="note"
      aria-labelledby={title === undefined ? undefined : titleId}
      className={cx("flex items-start gap-2.5 rounded-md px-3 py-2.5 text-sm", fill, className)}
    >
      <Icon icon={icon} className={cx("mt-0.5", ink)} />
      <div className="min-w-0 flex-1 text-ink">
        {title !== undefined && (
          <p id={titleId} className="font-medium">
            {title}
          </p>
        )}
        {children}
      </div>
      {action}
    </div>
  );
}
