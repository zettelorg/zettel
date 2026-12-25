import type { ComponentProps } from "react";

import { cx } from "./cx";

/** Text for screen readers only. */
export function VisuallyHidden({ className, ...props }: ComponentProps<"span">) {
  return <span {...props} className={cx("sr-only", className)} />;
}
