import type { ReactElement } from "react";

/** The owner holds the state. It must also take the requests to change it, or nothing closes. */
export interface ControlledOpen {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  defaultOpen?: undefined;
}

/** The component holds the state, and only reports it. */
export interface UncontrolledOpen {
  open?: undefined;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
}

/** For a popup that always has a trigger: a menu, a popover. */
export type OpenState = ControlledOpen | UncontrolledOpen;

/**
 * For a dialog. Either a trigger opens it, or its owner does with `open` and `onOpenChange`.
 * Anything else could never open, or never close.
 */
export type DialogOpening =
  | (UncontrolledOpen & {
      /** The element that opens the dialog. */
      trigger: ReactElement;
    })
  | (ControlledOpen & { trigger?: ReactElement });

interface LooseOpenState {
  open?: boolean | undefined;
  defaultOpen?: boolean | undefined;
  onOpenChange?: ((open: boolean) => void) | undefined;
}

/** The open state as a Base UI root takes it. Base UI's second argument is dropped. */
export function rootOpenProps({ open, defaultOpen, onOpenChange }: LooseOpenState) {
  return { open, defaultOpen, onOpenChange: (next: boolean) => onOpenChange?.(next) };
}
