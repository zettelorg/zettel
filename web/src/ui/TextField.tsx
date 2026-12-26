import { Field } from "@base-ui/react/field";
import type { ComponentProps, ReactNode } from "react";

import { cx } from "./cx";
import { fieldHint, fieldLabel, textInput } from "./recipes";

/** What every field shares: the text fields and `Select` take exactly these. */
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

/** Splits a field's props into what goes around the control and what goes on it. */
export function takeChrome<Props extends FieldChromeProps>({
  label,
  hideLabel,
  description,
  error,
  disabled,
  className,
  ...control
}: Props) {
  return { chrome: { label, hideLabel, description, error, disabled, className }, control };
}

interface FieldFrameProps extends FieldChromeProps {
  /** `button` when the control is one, as a select's is: a native label would click it. */
  labelFor?: "input" | "button";
  children: ReactNode;
}

/**
 * Label, description and error around one control, wired up by Base UI's Field. The control
 * inside is a `Field.Control`, or a Base UI control that knows Field, and takes every prop the
 * caller gave: Field then merges a caller's `aria-describedby` with the description and error.
 */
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

/** Everything a `Field.Control` takes, which is what an `<input>` takes plus `onValueChange`. */
export type FieldControlProps = Omit<ComponentProps<typeof Field.Control>, "className" | "render">;

export interface TextFieldProps extends FieldChromeProps, FieldControlProps {
  /** An `<Icon>` shown inside the control, before the text. */
  iconStart?: ReactNode;
  /** A small control inside the field, after the text: an `IconButton size="sm"`. */
  end?: ReactNode;
}

/** `onValueChange` gives the text; `onChange` the event. */
export function TextField({ iconStart, end, ...props }: TextFieldProps) {
  const { chrome, control } = takeChrome(props);
  return (
    <FieldFrame {...chrome}>
      <span className="relative flex">
        {iconStart != null && (
          <span className="pointer-events-none absolute inset-y-0 left-2.5 flex items-center text-ink-faint">
            {iconStart}
          </span>
        )}
        <Field.Control
          {...control}
          className={cx(textInput, iconStart != null && "pl-8.5", end != null && "pr-10")}
        />
        {end != null && <span className="absolute inset-y-0 right-2 flex items-center">{end}</span>}
      </span>
    </FieldFrame>
  );
}
