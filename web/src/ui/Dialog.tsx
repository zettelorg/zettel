import { Dialog as BaseDialog } from "@base-ui/react/dialog";
import { X } from "lucide-react";
import type { ReactElement, ReactNode, Ref, RefObject } from "react";

import { cx } from "./cx";
import { IconButton } from "./IconButton";
import { rootOpenProps, type DialogOpening } from "./open";
import { overlayFooter, overlayPopup, overlayTitle, overlayViewport, scrim } from "./recipes";

export type DialogSize = "sm" | "md" | "lg" | "xl";

const widths: Record<DialogSize, string> = {
  sm: "max-w-[25rem]",
  md: "max-w-[32.5rem]",
  lg: "max-w-[38.75rem]",
  // As tall as the window allows, for two panes side by side. A whole sheet on a narrow screen.
  xl: "h-full max-w-[70rem] shell:h-[min(46rem,100%)]",
};

const bareBody = "flex min-h-0 flex-1 flex-col text-sm";

export type DialogProps = DialogOpening & {
  /** The heading, and the dialog's accessible name. */
  title: ReactNode;
  /** One or two sentences under the title, read with it when the dialog opens. */
  description?: ReactNode;
  children?: ReactNode;
  /** Actions, in a bar at the bottom. Wrap the one that dismisses in `DialogClose`. */
  footer?: ReactNode;
  size?: DialogSize;
  /**
   * For a dialog with panes of its own: the content fills it, without the head and the padding
   * around it. The title is still the dialog's name, and is not drawn.
   */
  bare?: boolean;
  /** What gets focus on opening. The default is the first focusable element of the content. */
  initialFocus?: RefObject<HTMLElement | null>;
  className?: string;
  ref?: Ref<HTMLDivElement>;
};

/**
 * A modal dialog for a task that needs the user's whole attention. Focus stays inside it; Escape,
 * the close button and a click outside dismiss it, and focus returns to what opened it.
 *
 * It opens from its `trigger`, or from its owner through `open` and `onOpenChange`.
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
  bare = false,
  initialFocus,
  className,
  ref,
}: DialogProps) {
  return (
    <BaseDialog.Root {...rootOpenProps({ open, defaultOpen, onOpenChange })}>
      {trigger !== undefined && <BaseDialog.Trigger render={trigger} />}
      <BaseDialog.Portal>
        {/* Forced, because the shell keeps every screen inside the root of its drawer: Base UI
            then takes a dialog on a screen for a nested one, which gets no backdrop of its own. */}
        <BaseDialog.Backdrop forceRender className={scrim} />
        <BaseDialog.Viewport className={overlayViewport}>
          <BaseDialog.Popup
            ref={ref}
            initialFocus={initialFocus}
            className={cx(overlayPopup, widths[size], className)}
          >
            <header className={bare ? "sr-only" : "pt-4 pr-13 pb-3 pl-4.5"}>
              <BaseDialog.Title className={overlayTitle}>{title}</BaseDialog.Title>
              {description != null && (
                <BaseDialog.Description className="mt-1 text-sm wrap-anywhere text-ink-muted">
                  {description}
                </BaseDialog.Description>
              )}
            </header>
            {children != null && (
              <div
                className={bare ? bareBody : "min-h-0 overflow-y-auto px-4.5 pt-0.5 pb-4 text-sm"}
              >
                {children}
              </div>
            )}
            {footer != null && <footer className={overlayFooter}>{footer}</footer>}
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
