import type { LucideIcon, LucideProps } from "lucide-react";

import { cx } from "./cx";

export type IconSize = "xs" | "sm" | "md" | "lg" | "xl";

const pixels: Record<IconSize, number> = { xs: 12, sm: 14, md: 16, lg: 20, xl: 24 };

export interface IconProps extends Omit<LucideProps, "size" | "ref"> {
  /** A component from `lucide-react`, imported by name so only that icon is bundled. */
  icon: LucideIcon;
  size?: IconSize;
  /** Names the icon for screen readers. Leave it out when text beside the icon says the same. */
  label?: string;
}

/** Every icon in the app goes through here, so they share one stroke and one set of sizes. */
export function Icon({ icon: Glyph, size = "md", label, className, ...props }: IconProps) {
  const naming =
    label === undefined ? { "aria-hidden": true } : { role: "img", "aria-label": label };
  return (
    <Glyph
      strokeWidth={1.7}
      {...props}
      {...naming}
      size={pixels[size]}
      className={cx("shrink-0", className)}
    />
  );
}
