import { Checkbox as BaseCheckbox } from "@base-ui/react/checkbox";
import { Check, Minus } from "lucide-react";
import type { ReactNode } from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";

export interface CheckboxProps extends Omit<BaseCheckbox.Root.Props, "className" | "children"> {
  /** The label. Without one, give `aria-label`. */
  children?: ReactNode;
  className?: string | undefined;
}

export function Checkbox({ children, className, ...props }: CheckboxProps) {
  return (
    <label
      className={cx(
        "inline-flex min-h-6 items-start gap-2.5 text-sm text-ink has-data-disabled:cursor-not-allowed has-data-disabled:opacity-50 pointer-coarse:min-h-10 pointer-coarse:items-center",
        className,
      )}
    >
      <BaseCheckbox.Root
        {...props}
        className="relative mt-0.5 grid size-4 shrink-0 place-items-center rounded-xs border-[1.5px] border-line-control bg-canvas text-on-accent transition-colors after:absolute after:-inset-2 hover:border-ink-faint data-checked:border-accent data-checked:bg-accent data-indeterminate:border-accent data-indeterminate:bg-accent pointer-coarse:mt-0"
      >
        <BaseCheckbox.Indicator className="grid place-items-center">
          <Icon icon={props.indeterminate === true ? Minus : Check} size="xs" strokeWidth={3} />
        </BaseCheckbox.Indicator>
      </BaseCheckbox.Root>
      {children != null && <span className="min-w-0 pt-px">{children}</span>}
    </label>
  );
}
