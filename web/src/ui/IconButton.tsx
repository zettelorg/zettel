import { Button as BaseButton } from "@base-ui/react/button";
import type { LucideIcon } from "lucide-react";

import { buttonBase } from "./Button";
import { cx } from "./cx";
import { Icon } from "./Icon";

export type IconButtonVariant = "ghost" | "outline" | "soft";
export type IconButtonSize = "sm" | "md";

const variants: Record<IconButtonVariant, string> = {
  ghost: "text-ink-muted hover:bg-hover hover:text-ink active:bg-pressed",
  outline: "border border-line-strong text-ink hover:bg-hover active:bg-pressed",
  soft: "bg-hover text-ink hover:bg-pressed active:bg-pressed",
};

/** The small size keeps a 30px (40px on touch) target through an invisible margin. */
const sizes: Record<IconButtonSize, string> = {
  sm: "size-6 after:absolute after:-inset-[calc((var(--control-h)-1.5rem)/2)]",
  md: "size-control",
};

export interface IconButtonProps extends Omit<BaseButton.Props, "className" | "children"> {
  icon: LucideIcon;
  /** The accessible name, since the button shows no text. Wrap it in a `Tooltip` to show it. */
  label: string;
  variant?: IconButtonVariant;
  size?: IconButtonSize;
  /** For a toggle: `true` or `false` sets `aria-pressed` and the selected fill. */
  pressed?: boolean;
  className?: string | undefined;
}

/**
 * A button that shows only an icon. A disabled one gets no hover or focus, so a `Tooltip` around
 * it never shows; give it `focusableWhenDisabled` when the tooltip says why it is unavailable.
 */
export function IconButton({
  icon,
  label,
  variant = "ghost",
  size = "md",
  pressed,
  className,
  ...props
}: IconButtonProps) {
  return (
    <BaseButton
      {...props}
      aria-label={label}
      aria-pressed={pressed}
      className={cx(
        buttonBase,
        "relative aria-pressed:bg-selected aria-pressed:text-selected-ink",
        variants[variant],
        sizes[size],
        className,
      )}
    >
      <Icon icon={icon} />
    </BaseButton>
  );
}
