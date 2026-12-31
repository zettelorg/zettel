import { Popover as BasePopover } from "@base-ui/react/popover";
import type { ReactNode } from "react";

import { cx } from "./cx";
import { overlayLayer, popupMotion, popupSurface, type PopupAlign } from "./recipes";

export interface PopoverAtProps {
  /** What it stands at: a cell, a day, a chip. */
  anchor: Element | null;
  /** Read out when the focus goes into it. */
  "aria-label": string;
  /** Escape was pressed in it, or somebody has gone elsewhere: with a press beside it, or with Tab. */
  onClose: (how: "escape" | "beside") => void;
  align?: PopupAlign;
  className?: string;
  children: ReactNode;
}

/**
 * A `Popover` without a trigger of its own: open for as long as it is drawn, at something that was opened in
 * another way, as a cell is with a key. Who draws it puts the focus back.
 */
export function PopoverAt({
  anchor,
  "aria-label": label,
  onClose,
  align = "start",
  className,
  children,
}: PopoverAtProps) {
  return (
    <BasePopover.Root
      open
      onOpenChange={(open, { reason }) => {
        if (!open) onClose(reason === "escape-key" ? "escape" : "beside");
      }}
    >
      <BasePopover.Portal>
        <BasePopover.Positioner
          anchor={anchor}
          side="bottom"
          align={align}
          sideOffset={2}
          className={overlayLayer}
        >
          <BasePopover.Popup
            aria-label={label}
            finalFocus={false}
            className={cx(
              popupSurface,
              popupMotion,
              "max-w-[min(22rem,var(--available-width))] p-1.5",
              className,
            )}
          >
            {children}
          </BasePopover.Popup>
        </BasePopover.Positioner>
      </BasePopover.Portal>
    </BasePopover.Root>
  );
}
