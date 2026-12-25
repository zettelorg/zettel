import { Popover as BasePopover } from "@base-ui/react/popover";
import type { ReactElement, ReactNode, Ref } from "react";

import { cx } from "./cx";
import { popupMotion, popupSurface, type PopupAlign, type PopupSide } from "./recipes";

export interface PopoverProps {
  /** The element that opens the popover. */
  trigger: ReactElement;
  /** A heading inside the popover. It also names it for screen readers. */
  title?: ReactNode;
  children: ReactNode;
  side?: PopupSide;
  align?: PopupAlign;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  className?: string;
  ref?: Ref<HTMLDivElement>;
}

/** Content anchored to its trigger that does not block the page: a small form, a picker, details. */
export function Popover({
  trigger,
  title,
  children,
  side = "bottom",
  align = "start",
  open,
  defaultOpen,
  onOpenChange,
  className,
  ref,
}: PopoverProps) {
  return (
    <BasePopover.Root
      open={open}
      defaultOpen={defaultOpen}
      onOpenChange={(next) => onOpenChange?.(next)}
    >
      <BasePopover.Trigger render={trigger} />
      <BasePopover.Portal>
        <BasePopover.Positioner side={side} align={align} sideOffset={6} className="z-50">
          <BasePopover.Popup
            ref={ref}
            className={cx(
              popupSurface,
              popupMotion,
              "max-w-[min(22rem,var(--available-width))] p-3",
              className,
            )}
          >
            {title != null && (
              <BasePopover.Title className="mb-1.5 text-sm font-semibold">
                {title}
              </BasePopover.Title>
            )}
            {children}
          </BasePopover.Popup>
        </BasePopover.Positioner>
      </BasePopover.Portal>
    </BasePopover.Root>
  );
}

/** Makes its child close the popover. */
export function PopoverClose({ children }: { children: ReactElement }) {
  return <BasePopover.Close render={children} />;
}
