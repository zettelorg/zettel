import { useId, type ReactNode } from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";
import { statusTones, type StatusTone } from "./tones";

export type CalloutTone = StatusTone;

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
  const { icon, fill, ink } = statusTones[tone];
  return (
    <div
      role="note"
      aria-labelledby={title === undefined ? undefined : titleId}
      className={cx("flex items-start gap-2.5 rounded-md px-3 py-2.5 text-sm", fill, className)}
    >
      <Icon icon={icon} className={cx("mt-0.5", ink)} />
      {/* Where the text would be left with a narrow column, the action goes below it. */}
      <div className="flex min-w-0 flex-1 flex-wrap items-start gap-x-2.5 gap-y-2">
        <div className="min-w-0 flex-1 basis-48 text-ink">
          {title !== undefined && (
            <p id={titleId} className="font-medium">
              {title}
            </p>
          )}
          {children}
        </div>
        {action}
      </div>
    </div>
  );
}
