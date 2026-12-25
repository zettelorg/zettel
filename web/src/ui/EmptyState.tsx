import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";

export interface EmptyStateProps {
  icon?: LucideIcon;
  title: string;
  description?: ReactNode;
  /** One action, usually a `Button`: the way out of the empty state. */
  action?: ReactNode;
  className?: string;
}

export function EmptyState({ icon, title, description, action, className }: EmptyStateProps) {
  return (
    <div className={cx("flex flex-col items-center px-6 py-10 text-center", className)}>
      {icon && (
        <span className="mb-3 grid size-11 place-items-center rounded-md bg-accent-soft text-accent-text">
          <Icon icon={icon} size="lg" />
        </span>
      )}
      <p className="text-base font-semibold text-ink">{title}</p>
      {description != null && (
        <p className="mt-1 max-w-[42ch] text-sm text-pretty text-ink-muted">{description}</p>
      )}
      {action != null && <div className="mt-4">{action}</div>}
    </div>
  );
}
