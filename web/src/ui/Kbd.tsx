import type { ComponentProps } from "react";

import { cx } from "./cx";

/** A key or a key combination, as printed on the keyboard: `<Kbd>Ctrl K</Kbd>`. */
export function Kbd({ className, ...props }: ComponentProps<"kbd">) {
  return (
    <kbd
      {...props}
      className={cx(
        "inline-block rounded-xs border border-b-2 border-line-strong bg-canvas px-1.25 py-0.5 font-mono text-2xs leading-none font-medium whitespace-nowrap text-ink-muted",
        className,
      )}
    />
  );
}
