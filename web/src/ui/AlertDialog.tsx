import { AlertDialog as BaseAlertDialog } from "@base-ui/react/alert-dialog";
import { useRef, type ReactElement, type ReactNode } from "react";

import { Button } from "./Button";
import { cx } from "./cx";
import { overlayPopup, overlayViewport } from "./Dialog";
import { scrim } from "./recipes";

export type AlertDialogTone = "default" | "danger";

export interface AlertDialogProps {
  /** The question, naming what is about to happen: "Delete 3 pages?" */
  title: ReactNode;
  /** What happens next and whether it can be undone. */
  description: ReactNode;
  /** The verb of the action: "Delete", "Leave workspace". Never "OK". */
  confirmLabel: string;
  cancelLabel?: string;
  onConfirm: () => void;
  /** `danger` colours the confirm button for an action that destroys something. */
  tone?: AlertDialogTone;
  /** Shows the confirm button busy while the action runs. Control `open` to keep it up. */
  confirming?: boolean;
  trigger?: ReactElement;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
}

/**
 * Asks for a decision before something that cannot be taken back. Unlike `Dialog`, a click outside
 * does not dismiss it, and focus starts on Cancel, the choice that loses nothing.
 */
export function AlertDialog({
  title,
  description,
  confirmLabel,
  cancelLabel = "Cancel",
  onConfirm,
  tone = "default",
  confirming = false,
  trigger,
  open,
  defaultOpen,
  onOpenChange,
}: AlertDialogProps) {
  const cancelRef = useRef<HTMLButtonElement>(null);
  return (
    <BaseAlertDialog.Root
      open={open}
      defaultOpen={defaultOpen}
      onOpenChange={(next) => onOpenChange?.(next)}
    >
      {trigger !== undefined && <BaseAlertDialog.Trigger render={trigger} />}
      <BaseAlertDialog.Portal>
        <BaseAlertDialog.Backdrop className={scrim} />
        <BaseAlertDialog.Viewport className={overlayViewport}>
          <BaseAlertDialog.Popup
            initialFocus={cancelRef}
            className={cx(overlayPopup, "max-w-[25rem]")}
          >
            <div className="px-4.5 pt-4 pb-4">
              <BaseAlertDialog.Title className="text-lg leading-tight font-semibold text-balance">
                {title}
              </BaseAlertDialog.Title>
              <BaseAlertDialog.Description className="mt-1.5 text-sm text-pretty text-ink-muted">
                {description}
              </BaseAlertDialog.Description>
            </div>
            <footer className="flex flex-wrap items-center justify-end gap-2 bg-sunken px-4.5 py-2.5">
              <BaseAlertDialog.Close render={<Button ref={cancelRef}>{cancelLabel}</Button>} />
              <Button
                variant={tone === "danger" ? "danger" : "primary"}
                loading={confirming}
                onClick={onConfirm}
              >
                {confirmLabel}
              </Button>
            </footer>
          </BaseAlertDialog.Popup>
        </BaseAlertDialog.Viewport>
      </BaseAlertDialog.Portal>
    </BaseAlertDialog.Root>
  );
}
