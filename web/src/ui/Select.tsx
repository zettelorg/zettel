import { Select as BaseSelect } from "@base-ui/react/select";
import { Check, ChevronDown } from "lucide-react";
import type { Ref } from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";
import { fieldLabel, menuRow, popupMotion, popupSurface } from "./recipes";

export interface SelectOption<Value extends string> {
  value: Value;
  label: string;
  disabled?: boolean;
}

export type SelectVariant = "outline" | "ghost";

const triggers: Record<SelectVariant, string> = {
  outline: "border border-line-control bg-canvas hover:border-ink-faint",
  ghost: "border border-line text-ink hover:bg-hover",
};

export interface SelectProps<Value extends string> {
  label: string;
  hideLabel?: boolean;
  options: readonly SelectOption<Value>[];
  value?: Value | null;
  defaultValue?: Value;
  onValueChange?: (value: Value) => void;
  placeholder?: string;
  variant?: SelectVariant;
  disabled?: boolean;
  /** Set to send the value with a form. */
  name?: string;
  defaultOpen?: boolean;
  className?: string;
  ref?: Ref<HTMLButtonElement>;
}

/** Picks one of a short list. Type a letter while it is open or focused to jump to an option. */
export function Select<Value extends string>({
  label,
  hideLabel = false,
  options,
  value,
  defaultValue,
  onValueChange,
  placeholder = "Select",
  variant = "outline",
  disabled = false,
  name,
  defaultOpen = false,
  className,
  ref,
}: SelectProps<Value>) {
  return (
    <div className={cx("flex min-w-0 flex-col gap-1.5", className)}>
      <BaseSelect.Root<Value>
        items={options}
        {...(value !== undefined && { value })}
        {...(defaultValue !== undefined && { defaultValue })}
        {...(name !== undefined && { name })}
        onValueChange={(next) => {
          if (next !== null) onValueChange?.(next);
        }}
        disabled={disabled}
        defaultOpen={defaultOpen}
      >
        <BaseSelect.Label className={hideLabel ? "sr-only" : fieldLabel}>{label}</BaseSelect.Label>
        <BaseSelect.Trigger
          ref={ref}
          className={cx(
            "flex h-control min-w-0 items-center justify-between gap-1.5 rounded-sm pr-1.5 pl-2.5 text-sm text-ink transition-colors select-none data-disabled:cursor-not-allowed data-disabled:opacity-50 data-popup-open:bg-hover",
            triggers[variant],
          )}
        >
          <BaseSelect.Value
            placeholder={placeholder}
            className="truncate data-placeholder:text-ink-faint"
          />
          <BaseSelect.Icon className="text-ink-muted">
            <Icon icon={ChevronDown} size="sm" />
          </BaseSelect.Icon>
        </BaseSelect.Trigger>
        <BaseSelect.Portal>
          <BaseSelect.Positioner
            sideOffset={4}
            alignItemWithTrigger={false}
            className="z-50 outline-none"
          >
            <BaseSelect.Popup className={cx(popupSurface, popupMotion, "min-w-(--anchor-width)")}>
              <BaseSelect.List className="max-h-[min(20rem,var(--available-height))] overflow-y-auto p-1">
                {options.map((option) => (
                  <BaseSelect.Item
                    key={option.value}
                    value={option.value}
                    disabled={option.disabled === true}
                    className={cx(menuRow, "pr-1.5")}
                  >
                    <BaseSelect.ItemText className="min-w-0 flex-1 truncate">
                      {option.label}
                    </BaseSelect.ItemText>
                    <BaseSelect.ItemIndicator className="text-accent-text">
                      <Icon icon={Check} size="sm" />
                    </BaseSelect.ItemIndicator>
                  </BaseSelect.Item>
                ))}
              </BaseSelect.List>
            </BaseSelect.Popup>
          </BaseSelect.Positioner>
        </BaseSelect.Portal>
      </BaseSelect.Root>
    </div>
  );
}
