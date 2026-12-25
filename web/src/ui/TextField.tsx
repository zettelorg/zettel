import { Field } from "@base-ui/react/field";
import type { ComponentProps, ReactNode } from "react";

import { cx } from "./cx";
import { controlField, fieldHint, fieldLabel } from "./recipes";

export interface FieldChromeProps {
  /** Always given. `hideLabel` keeps it for screen readers when the design shows none. */
  label: string;
  hideLabel?: boolean;
  /** Help shown under the control and read after its label. */
  description?: ReactNode;
  /** A validation message. Giving one marks the control invalid and announces the message. */
  error?: string | null | undefined;
  disabled?: boolean | undefined;
  className?: string | undefined;
}

interface FieldFrameProps extends FieldChromeProps {
  children: ReactNode;
}

/** Label, description and error around one control, wired up by Base UI's Field. */
export function FieldFrame({
  label,
  hideLabel = false,
  description,
  error,
  disabled,
  className,
  children,
}: FieldFrameProps) {
  const message = error == null || error === "" ? null : error;
  return (
    <Field.Root
      invalid={message !== null}
      disabled={disabled}
      className={cx("flex min-w-0 flex-col gap-1.5", className)}
    >
      <Field.Label className={hideLabel ? "sr-only" : fieldLabel}>{label}</Field.Label>
      {children}
      {description != null && (
        <Field.Description className={fieldHint}>{description}</Field.Description>
      )}
      {message !== null && (
        <Field.Error match className="text-xs font-medium text-danger">
          {message}
        </Field.Error>
      )}
    </Field.Root>
  );
}

export interface TextFieldProps
  extends FieldChromeProps, Omit<ComponentProps<typeof Field.Control>, "className" | "render"> {
  /** An `<Icon>` shown inside the control, before the text. */
  iconStart?: ReactNode;
}

export function TextField({
  label,
  hideLabel,
  description,
  error,
  disabled,
  className,
  iconStart,
  ...props
}: TextFieldProps) {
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
        {iconStart != null && (
          <span className="pointer-events-none absolute inset-y-0 left-2.5 flex items-center text-ink-faint">
            {iconStart}
          </span>
        )}
        <Field.Control
          {...props}
          className={cx(
            controlField,
            "h-[calc(var(--control-h)+4px)] px-2.5",
            iconStart != null && "pl-8.5",
          )}
        />
      </span>
    </FieldFrame>
  );
}
