import { Popover as BasePopover } from "@base-ui/react/popover";
import type { ReactElement, ReactNode, Ref } from "react";

import { cx } from "./cx";
import { rootOpenProps, type OpenState } from "./open";
import {
  overlayLayer,
  popupMotion,
  popupSurface,
  type PopupAlign,
  type PopupSide,
} from "./recipes";

/** A popover is a dialog to a screen reader, so it has a name: its heading, or a label. */
type PopoverNaming =
  | { title: ReactNode; "aria-label"?: undefined }
  | { title?: undefined; "aria-label": string };

export type PopoverProps = PopoverNaming &
  OpenState & {
    /** The element that opens the popover. */
    trigger: ReactElement;
    children: ReactNode;
    side?: PopupSide;
    align?: PopupAlign;
    className?: string;
    ref?: Ref<HTMLDivElement>;
  };

/** Content anchored to its trigger that does not block the page: a small form, a picker, details. */
export function Popover({
  trigger,
  title,
  "aria-label": ariaLabel,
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
    <BasePopover.Root {...rootOpenProps({ open, defaultOpen, onOpenChange })}>
      <BasePopover.Trigger render={trigger} />
      <BasePopover.Portal>
        <BasePopover.Positioner side={side} align={align} sideOffset={6} className={overlayLayer}>
          <BasePopover.Popup
            ref={ref}
            aria-label={ariaLabel}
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

export interface PopoverCloseProps extends Omit<BasePopover.Close.Props, "render" | "children"> {
  children: ReactElement;
}

/** Makes its child close the popover. Other props and the ref pass through to the child. */
export function PopoverClose({ children, ...props }: PopoverCloseProps) {
  return <BasePopover.Close {...props} render={children} />;
}
