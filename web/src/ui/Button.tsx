import { Button as BaseButton } from "@base-ui/react/button";
import type { ReactNode } from "react";

import { cx } from "./cx";
import { Spinner } from "./Spinner";

export type ButtonVariant = "primary" | "outline" | "soft" | "ghost" | "danger";
export type ButtonSize = "sm" | "md" | "lg";

const variants: Record<ButtonVariant, string> = {
  primary: "bg-accent text-on-accent hover:bg-accent-hover active:bg-accent-hover",
  outline: "border border-line-strong text-ink hover:bg-hover active:bg-pressed",
  soft: "bg-hover text-ink hover:bg-pressed active:bg-pressed",
  ghost: "text-ink-muted hover:bg-hover hover:text-ink active:bg-pressed",
  danger: "bg-danger text-on-danger hover:bg-danger-hover active:bg-danger-hover",
};

const sizes: Record<ButtonSize, string> = {
  sm: "h-[calc(var(--control-h)-4px)] gap-1 px-2 text-xs",
  md: "h-control gap-1.5 px-2.5 text-sm",
  lg: "h-[calc(var(--control-h)+6px)] gap-2 px-3.5 text-base",
};

export const buttonBase =
  "inline-flex shrink-0 items-center justify-center rounded-sm font-medium whitespace-nowrap transition-colors select-none data-disabled:cursor-not-allowed data-disabled:opacity-50";

/** A button has a name: its text, or `aria-label` when it shows only an icon. */
type ButtonNaming =
  | { children: ReactNode; "aria-label"?: string | undefined }
  | { children?: undefined; "aria-label": string };

export type ButtonProps = Omit<BaseButton.Props, "className" | "children" | "aria-label"> &
  ButtonNaming & {
    variant?: ButtonVariant;
    size?: ButtonSize;
    /** Shows a spinner and stops clicks. The button keeps its place in the tab order. */
    loading?: boolean;
    /** An `<Icon>` before or after the label. */
    iconStart?: ReactNode;
    iconEnd?: ReactNode;
    className?: string | undefined;
  };

export function Button({
  variant = "outline",
  size = "md",
  loading = false,
  iconStart,
  iconEnd,
  className,
  disabled = false,
  children,
  ...props
}: ButtonProps) {
  return (
    <BaseButton
      {...props}
      disabled={disabled || loading}
      focusableWhenDisabled={loading || props.focusableWhenDisabled === true}
      aria-busy={loading || undefined}
      className={cx(buttonBase, variants[variant], sizes[size], className)}
    >
      {loading ? <Spinner size="sm" label={null} /> : iconStart}
      {children}
      {iconEnd}
    </BaseButton>
  );
}
