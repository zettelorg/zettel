import { Select as BaseSelect } from "@base-ui/react/select";
import { Check, ChevronDown } from "lucide-react";
import type { Ref } from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";
import { menuRow, overlayLayer, popupMotion, popupSurface } from "./recipes";
import { FieldFrame, takeChrome, type FieldChromeProps } from "./TextField";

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

/** Its owner holds the value, and then must take the changes, or it holds its own. */
type SelectValue<Value extends string> =
  | { value: Value | null; onValueChange: (value: Value) => void; defaultValue?: undefined }
  | { value?: undefined; defaultValue?: Value; onValueChange?: (value: Value) => void };

export type SelectProps<Value extends string> = FieldChromeProps &
  SelectValue<Value> & {
    options: readonly SelectOption<Value>[];
    placeholder?: string;
    variant?: SelectVariant;
    /** Set to send the value with a form. */
    name?: string;
    defaultOpen?: boolean;
    ref?: Ref<HTMLButtonElement>;
  };

/**
 * Picks one of a short list. Type a letter while it is open or focused to jump to an option. It
 * takes `label`, `description` and `error` as the text fields do.
 */
export function Select<Value extends string>({
  options,
  value,
  defaultValue,
  onValueChange,
  placeholder = "Select",
  variant = "outline",
  name,
  defaultOpen = false,
  ref,
  ...props
}: SelectProps<Value>) {
  const { chrome } = takeChrome(props);
  const disabled = chrome.disabled ?? false;
  return (
    <FieldFrame {...chrome} labelFor="button">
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
        <BaseSelect.Trigger
          ref={ref}
          className={cx(
            "flex h-control min-w-0 items-center justify-between gap-1.5 rounded-sm pr-1.5 pl-2.5 text-sm text-ink transition-colors select-none data-disabled:cursor-not-allowed data-disabled:opacity-50 data-invalid:border-danger data-popup-open:bg-hover",
            triggers[variant],
          )}
        >
          {/* Muted, not faint: the trigger takes a hover fill, and may sit on a raised surface. */}
          <BaseSelect.Value
            placeholder={placeholder}
            className="min-w-0 truncate data-placeholder:text-ink-muted"
          />
          <BaseSelect.Icon className="text-ink-muted">
            <Icon icon={ChevronDown} size="sm" />
          </BaseSelect.Icon>
        </BaseSelect.Trigger>
        <BaseSelect.Portal>
          <BaseSelect.Positioner
            sideOffset={4}
            alignItemWithTrigger={false}
            className={cx(overlayLayer, "outline-none")}
          >
            <BaseSelect.Popup
              className={cx(
                popupSurface,
                popupMotion,
                "max-w-(--available-width) min-w-(--anchor-width)",
              )}
            >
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
                    <BaseSelect.ItemIndicator className="shrink-0 text-accent-text">
                      <Icon icon={Check} size="sm" />
                    </BaseSelect.ItemIndicator>
                  </BaseSelect.Item>
                ))}
              </BaseSelect.List>
            </BaseSelect.Popup>
          </BaseSelect.Positioner>
        </BaseSelect.Portal>
      </BaseSelect.Root>
    </FieldFrame>
  );
}
