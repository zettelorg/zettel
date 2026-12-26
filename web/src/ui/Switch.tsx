import { Switch as BaseSwitch } from "@base-ui/react/switch";
import { useId, type ReactNode } from "react";

import { cx } from "./cx";

export interface SwitchProps extends Omit<BaseSwitch.Root.Props, "className" | "children"> {
  label: ReactNode;
  /** A second line under the label, read as the switch's description. */
  description?: ReactNode;
  hideLabel?: boolean;
  className?: string | undefined;
}

/** An on/off setting that takes effect at once. The label sits before the switch. */
export function Switch({
  label,
  description,
  hideLabel = false,
  className,
  ...props
}: SwitchProps) {
  const labelId = useId();
  const descriptionId = useId();
  return (
    <label
      className={cx(
        "flex min-h-6 items-center gap-3 text-sm text-ink has-data-disabled:cursor-not-allowed has-data-disabled:opacity-50 pointer-coarse:min-h-10",
        className,
      )}
    >
      <span className={hideLabel ? "sr-only" : "min-w-0 flex-1"}>
        <span id={labelId} className="block font-medium">
          {label}
        </span>
        {description != null && (
          <span id={descriptionId} className="block text-xs text-ink-muted">
            {description}
          </span>
        )}
      </span>
      {/* Named by the label's text alone, so the description is not read twice. */}
      <BaseSwitch.Root
        {...props}
        aria-labelledby={labelId}
        aria-describedby={description == null ? undefined : descriptionId}
        className="relative h-5 w-8.5 shrink-0 rounded-full bg-ink-faint transition-colors after:absolute after:-inset-2 data-checked:bg-accent"
      >
        <BaseSwitch.Thumb className="block size-3.5 translate-x-0.75 translate-y-0.75 rounded-full bg-canvas transition-transform data-checked:translate-x-4.25 data-checked:bg-on-accent" />
      </BaseSwitch.Root>
    </label>
  );
}
