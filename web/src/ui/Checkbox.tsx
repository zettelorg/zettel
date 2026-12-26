import { Checkbox as BaseCheckbox } from "@base-ui/react/checkbox";
import { Check, Minus } from "lucide-react";

import {
  ChoiceLabel,
  choiceTarget,
  type ChoiceChromeProps,
  type ChoiceState,
  type ChoiceStateKeys,
} from "./choice";
import { cx } from "./cx";
import { Icon } from "./Icon";

export type CheckboxProps = ChoiceChromeProps &
  ChoiceState &
  Omit<BaseCheckbox.Root.Props, "className" | "children" | ChoiceStateKeys>;

export function Checkbox({
  label,
  description,
  hideLabel,
  className,
  onCheckedChange,
  ...props
}: CheckboxProps) {
  return (
    <ChoiceLabel
      label={label}
      description={description}
      hideLabel={hideLabel}
      className={cx("inline-flex items-start gap-2.5 pointer-coarse:items-center", className)}
      text="after"
      textClassName="min-w-0 pt-px"
    >
      {(naming) => (
        <BaseCheckbox.Root
          {...props}
          {...naming}
          onCheckedChange={(checked) => onCheckedChange?.(checked)}
          className={cx(
            choiceTarget,
            "mt-0.5 grid size-4 shrink-0 place-items-center rounded-xs border-[1.5px] border-line-control bg-canvas text-on-accent transition-colors hover:border-ink-faint data-checked:border-accent data-checked:bg-accent data-indeterminate:border-accent data-indeterminate:bg-accent pointer-coarse:mt-0",
          )}
        >
          <BaseCheckbox.Indicator className="grid place-items-center">
            <Icon icon={props.indeterminate === true ? Minus : Check} size="xs" strokeWidth={3} />
          </BaseCheckbox.Indicator>
        </BaseCheckbox.Root>
      )}
    </ChoiceLabel>
  );
}
