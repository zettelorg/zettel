import { Field } from "@base-ui/react/field";
import type { ComponentProps, ReactNode } from "react";

import { cx } from "./cx";
import { controlField, fieldHint, fieldLabel } from "./recipes";

/** What every field shares: `TextField`, `TextArea` and `Select` take exactly these. */
export interface FieldChromeProps {
  /** Always given. `hideLabel` keeps it for screen readers when the design shows none. */
  label: string;
  hideLabel?: boolean | undefined;
  /** Help shown under the control and read after its label. */
  description?: ReactNode;
  /**
   * A validation message. Giving one marks the control invalid. It is read with the control when
   * focus arrives, and announced once if it appears while the field is in use.
   */
  error?: string | null | undefined;
  disabled?: boolean | undefined;
  className?: string | undefined;
}

interface FieldFrameProps extends FieldChromeProps {
  /** `text` when the control is a button, as a select's is: a native label would click it. */
  labelFor?: "input" | "button";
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
  labelFor = "input",
  children,
}: FieldFrameProps) {
  const message = error == null || error === "" ? null : error;
  const labelClass = hideLabel ? "sr-only" : cx(fieldLabel, "mb-1.5");
  return (
    <Field.Root
      invalid={message !== null}
      disabled={disabled}
      className={cx("flex min-w-0 flex-col", className)}
    >
      {labelFor === "input" ? (
        <Field.Label className={labelClass}>{label}</Field.Label>
      ) : (
        <Field.Label nativeLabel={false} render={<div />} className={labelClass}>
          {label}
        </Field.Label>
      )}
      {children}
      {description != null && (
        <Field.Description className={cx(fieldHint, "mt-1.5")}>{description}</Field.Description>
      )}
      {/* Always in the page, so that a message arriving in it is announced, once. The control
          is described by the message too, which is read only when focus arrives. */}
      <div aria-live="polite" aria-atomic="true">
        {message !== null && (
          <Field.Error match className="mt-1.5 text-xs font-medium text-danger">
            {message}
          </Field.Error>
        )}
      </div>
    </Field.Root>
  );
}

export interface TextFieldProps
  extends FieldChromeProps, Omit<ComponentProps<typeof Field.Control>, "className" | "render"> {
  /** An `<Icon>` shown inside the control, before the text. */
  iconStart?: ReactNode;
}

/** `onValueChange` gives the text; `onChange` the event. */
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
      hideLabel={hideLabel}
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
