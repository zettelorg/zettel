import { Field } from "@base-ui/react/field";
import { Eye, EyeOff } from "lucide-react";
import { useState, type ComponentProps } from "react";

import { cx } from "./cx";
import { IconButton } from "./IconButton";
import { controlField } from "./recipes";
import { FieldFrame, type FieldChromeProps } from "./TextField";

export interface PasswordFieldProps
  extends
    FieldChromeProps,
    Omit<ComponentProps<typeof Field.Control>, "className" | "render" | "type"> {
  /** Tells a password manager whether to fill in the saved password or to offer a new one. */
  autoComplete: "current-password" | "new-password";
}

/** A password, with a button that shows it. */
export function PasswordField({
  label,
  hideLabel,
  description,
  error,
  disabled,
  className,
  ...props
}: PasswordFieldProps) {
  const [shown, setShown] = useState(false);
  return (
    <FieldFrame
      label={label}
      hideLabel={hideLabel ?? false}
      description={description}
      error={error}
      disabled={disabled}
      className={className}
    >
      <span className="relative flex">
        <Field.Control
          {...props}
          type={shown ? "text" : "password"}
          autoCapitalize="none"
          spellCheck={false}
          className={cx(controlField, "h-[calc(var(--control-h)+4px)] pr-10 pl-2.5")}
        />
        <span className="absolute inset-y-0 right-2 flex items-center">
          <IconButton
            icon={shown ? EyeOff : Eye}
            label="Show password"
            size="sm"
            pressed={shown}
            disabled={disabled ?? false}
            onClick={() => setShown(!shown)}
          />
        </span>
      </span>
    </FieldFrame>
  );
}
