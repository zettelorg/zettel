import { Switch as BaseSwitch } from "@base-ui/react/switch";

import {
  ChoiceLabel,
  choiceTarget,
  type ChoiceChromeProps,
  type ChoiceState,
  type ChoiceStateKeys,
} from "./choice";
import { cx } from "./cx";

export type SwitchProps = ChoiceChromeProps &
  ChoiceState &
  Omit<BaseSwitch.Root.Props, "className" | "children" | ChoiceStateKeys>;

/** An on/off setting that takes effect at once. The label sits before the switch. */
export function Switch({
  label,
  description,
  hideLabel,
  className,
  onCheckedChange,
  ...props
}: SwitchProps) {
  return (
    <ChoiceLabel
      label={label}
      description={description}
      hideLabel={hideLabel}
      className={cx("flex items-center gap-3", className)}
      text="before"
      textClassName="min-w-0 flex-1"
      labelClassName="block font-medium"
    >
      {(naming) => (
        <BaseSwitch.Root
          {...props}
          {...naming}
          onCheckedChange={(checked) => onCheckedChange?.(checked)}
          className={cx(
            choiceTarget,
            "h-5 w-8.5 shrink-0 rounded-full bg-ink-faint transition-colors data-checked:bg-accent",
          )}
        >
          <BaseSwitch.Thumb className="block size-3.5 translate-x-0.75 translate-y-0.75 rounded-full bg-canvas transition-transform data-checked:translate-x-4.25 data-checked:bg-on-accent" />
        </BaseSwitch.Root>
      )}
    </ChoiceLabel>
  );
}
