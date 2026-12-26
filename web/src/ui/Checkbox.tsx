import { Checkbox as BaseCheckbox } from "@base-ui/react/checkbox";
import { Check, Minus } from "lucide-react";
import { useId, type ReactNode } from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";

export interface CheckboxProps extends Omit<BaseCheckbox.Root.Props, "className" | "children"> {
  /** Always given, as on `Switch`. `hideLabel` keeps it for screen readers only. */
  label: ReactNode;
  /** A second line under the label, read as the checkbox's description. */
  description?: ReactNode;
  hideLabel?: boolean;
  className?: string | undefined;
}

export function Checkbox({
  label,
  description,
  hideLabel = false,
  className,
  ...props
}: CheckboxProps) {
  const labelId = useId();
  const descriptionId = useId();
  return (
    <label
      className={cx(
        "inline-flex min-h-6 items-start gap-2.5 text-sm text-ink has-data-disabled:cursor-not-allowed has-data-disabled:opacity-50 pointer-coarse:min-h-10 pointer-coarse:items-center",
        className,
      )}
    >
      {/* Named by the label's text alone, so the description is not read twice. */}
      <BaseCheckbox.Root
        {...props}
        aria-labelledby={labelId}
        aria-describedby={description == null ? undefined : descriptionId}
        className="relative mt-0.5 grid size-4 shrink-0 place-items-center rounded-xs border-[1.5px] border-line-control bg-canvas text-on-accent transition-colors after:absolute after:-inset-2 hover:border-ink-faint data-checked:border-accent data-checked:bg-accent data-indeterminate:border-accent data-indeterminate:bg-accent pointer-coarse:mt-0"
      >
        <BaseCheckbox.Indicator className="grid place-items-center">
          <Icon icon={props.indeterminate === true ? Minus : Check} size="xs" strokeWidth={3} />
        </BaseCheckbox.Indicator>
      </BaseCheckbox.Root>
      <span className={hideLabel ? "sr-only" : "min-w-0 pt-px"}>
        <span id={labelId} className="block">
          {label}
        </span>
        {description != null && (
          <span id={descriptionId} className="block text-xs text-ink-muted">
            {description}
          </span>
        )}
      </span>
    </label>
  );
}
