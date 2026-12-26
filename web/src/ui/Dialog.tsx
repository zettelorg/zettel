import { Dialog as BaseDialog } from "@base-ui/react/dialog";
import { X } from "lucide-react";
import type { ReactElement, ReactNode, Ref, RefObject } from "react";

import { cx } from "./cx";
import { IconButton } from "./IconButton";
import { scrim } from "./recipes";

export type DialogSize = "sm" | "md" | "lg";

const widths: Record<DialogSize, string> = {
  sm: "max-w-[25rem]",
  md: "max-w-[32.5rem]",
  lg: "max-w-[38.75rem]",
};

/** Where an overlay sits: a sheet at the bottom on narrow screens, high in the window otherwise. */
export const overlayViewport =
  "fixed inset-0 z-(--layer-overlay) grid items-end justify-items-center p-2 shell:items-start shell:px-4 shell:pt-[11vh] shell:pb-4";

export const overlayPopup =
  "relative flex max-h-full w-full flex-col overflow-hidden rounded-lg border border-line bg-surface text-ink shadow-lg outline-none transition-[opacity,translate,scale] duration-(--dur-base) data-starting-style:translate-y-1.5 data-starting-style:scale-[0.985] data-starting-style:opacity-0 data-ending-style:translate-y-1.5 data-ending-style:scale-[0.985] data-ending-style:opacity-0";

export interface DialogProps {
  /** The heading, and the dialog's accessible name. */
  title: ReactNode;
  /** One or two sentences under the title, read with it when the dialog opens. */
  description?: ReactNode;
  children?: ReactNode;
  /** Actions, in a bar at the bottom. Wrap the one that dismisses in `DialogClose`. */
  footer?: ReactNode;
  /** The element that opens the dialog. Leave it out and use `open` to control it instead. */
  trigger?: ReactElement;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  size?: DialogSize;
  /** What gets focus on opening. The default is the first focusable element of the content. */
  initialFocus?: RefObject<HTMLElement | null>;
  className?: string;
  ref?: Ref<HTMLDivElement>;
}

/**
 * A modal dialog for a task that needs the user's whole attention. Focus stays inside it; Escape,
 * the close button and a click outside dismiss it, and focus returns to what opened it.
 */
export function Dialog({
  title,
  description,
  children,
  footer,
  trigger,
  open,
  defaultOpen,
  onOpenChange,
  size = "md",
  initialFocus,
  className,
  ref,
}: DialogProps) {
  return (
    <BaseDialog.Root
      open={open}
      defaultOpen={defaultOpen}
      onOpenChange={(next) => onOpenChange?.(next)}
    >
      {trigger !== undefined && <BaseDialog.Trigger render={trigger} />}
      <BaseDialog.Portal>
        <BaseDialog.Backdrop className={scrim} />
        <BaseDialog.Viewport className={overlayViewport}>
          <BaseDialog.Popup
            ref={ref}
            initialFocus={initialFocus}
            className={cx(overlayPopup, widths[size], className)}
          >
            <header className="pt-4 pr-13 pb-3 pl-4.5">
              <BaseDialog.Title className="text-lg leading-tight font-semibold text-balance">
                {title}
              </BaseDialog.Title>
              {description != null && (
                <BaseDialog.Description className="mt-1 text-sm text-ink-muted">
                  {description}
                </BaseDialog.Description>
              )}
            </header>
            {children != null && (
              <div className="min-h-0 overflow-y-auto px-4.5 pt-0.5 pb-4 text-sm">{children}</div>
            )}
            {footer != null && (
              <footer className="flex flex-wrap items-center justify-end gap-2 bg-sunken px-4.5 py-2.5">
                {footer}
              </footer>
            )}
            {/* Last in the DOM, so focus starts on the content and not on the way out. */}
            <div className="absolute top-2.5 right-2.5">
              <BaseDialog.Close render={<IconButton icon={X} label="Close" />} />
            </div>
          </BaseDialog.Popup>
        </BaseDialog.Viewport>
      </BaseDialog.Portal>
    </BaseDialog.Root>
  );
}

export interface DialogCloseProps extends Omit<BaseDialog.Close.Props, "render" | "children"> {
  children: ReactElement;
}

/**
 * Makes its child, usually a `Button` in the footer, close the dialog. Other props and the ref
 * pass through to the child, so it can sit inside or around a `Tooltip`.
 */
export function DialogClose({ children, ...props }: DialogCloseProps) {
  return <BaseDialog.Close {...props} render={children} />;
}
