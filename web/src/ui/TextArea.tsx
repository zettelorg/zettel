import { Field } from "@base-ui/react/field";
import type { ComponentProps } from "react";

import { cx } from "./cx";
import { controlField } from "./recipes";
import { FieldFrame, type FieldChromeProps } from "./TextField";

export interface TextAreaProps
  extends FieldChromeProps, Omit<ComponentProps<"textarea">, "className" | "disabled"> {
  /** The text after each change, as on `TextField`. */
  onValueChange?: (value: string) => void;
}

export function TextArea({
  label,
  hideLabel,
  description,
  error,
  disabled,
  className,
  rows = 3,
  onValueChange,
  ...props
}: TextAreaProps) {
  return (
    <FieldFrame
      label={label}
      hideLabel={hideLabel}
      description={description}
      error={error}
      disabled={disabled}
      className={className}
    >
      <Field.Control
        render={<textarea {...props} rows={rows} />}
        onValueChange={(value) => onValueChange?.(value)}
        className={cx(
          controlField,
          "block min-h-[calc(var(--control-h)+4px)] resize-y px-2.5 py-1.5",
        )}
      />
    </FieldFrame>
  );
}
