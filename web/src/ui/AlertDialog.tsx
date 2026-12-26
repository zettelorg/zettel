import { AlertDialog as BaseAlertDialog } from "@base-ui/react/alert-dialog";
import { useRef, useState, type ReactElement, type ReactNode, type Ref } from "react";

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
  /**
   * Runs the action. Return its promise for work that takes time: the confirm button is busy and
   * the dialog cannot be dismissed until it settles, and it stays open if the promise rejects.
   */
  onConfirm: () => unknown;
  /** `danger` colours the confirm button for an action that destroys something. */
  tone?: AlertDialogTone;
  /** Shows the confirm button busy, for work tracked outside the dialog. */
  confirming?: boolean;
  trigger?: ReactElement;
  /**
   * Leave `open` out and the dialog closes itself once the action has run. Pass it and the dialog
   * is yours to close: it asks through `onOpenChange`, and after a confirm it waits for you.
   */
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  ref?: Ref<HTMLDivElement>;
}

type ConfirmOptions = Pick<
  AlertDialogProps,
  "open" | "defaultOpen" | "onOpenChange" | "onConfirm" | "confirming"
>;

/** The dialog's own open state, and the action in flight. */
function useConfirm({ open, defaultOpen, onOpenChange, onConfirm, confirming }: ConfirmOptions) {
  const [ownOpen, setOwnOpen] = useState(defaultOpen ?? false);
  const [pending, setPending] = useState(false);
  const busy = pending || confirming === true;

  const setOpen = (next: boolean) => {
    setOwnOpen(next);
    onOpenChange?.(next);
  };
  // A controlled dialog is closed by its owner, who knows when the work is done.
  const closeOwn = () => {
    if (open === undefined) setOpen(false);
  };

  return {
    open: open ?? ownOpen,
    busy,
    /** Escape, Cancel and the trigger. Nothing dismisses the dialog while the action runs. */
    requestOpen: (next: boolean) => {
      if (!busy) setOpen(next);
    },
    confirm: () => {
      const result = onConfirm();
      if (!(result instanceof Promise)) {
        closeOwn();
        return;
      }
      setPending(true);
      const settled = result.then(
        () => true,
        () => false,
      );
      void settled.then((succeeded) => {
        setPending(false);
        if (succeeded) closeOwn();
      });
    },
  };
}

/**
 * Asks for a decision before something that cannot be taken back. Unlike `Dialog`, a click outside
 * does not dismiss it, and focus starts on Cancel, the choice that loses nothing. The action runs
 * once: the dialog closes after it, or shows it busy while it runs.
 */
export function AlertDialog({
  title,
  description,
  confirmLabel,
  cancelLabel = "Cancel",
  tone = "default",
  trigger,
  ref,
  ...state
}: AlertDialogProps) {
  const { open, busy, requestOpen, confirm } = useConfirm(state);
  const cancelRef = useRef<HTMLButtonElement>(null);
  return (
    <BaseAlertDialog.Root open={open} onOpenChange={requestOpen}>
      {trigger !== undefined && <BaseAlertDialog.Trigger render={trigger} />}
      <BaseAlertDialog.Portal>
        <BaseAlertDialog.Backdrop className={scrim} />
        <BaseAlertDialog.Viewport className={overlayViewport}>
          <BaseAlertDialog.Popup
            ref={ref}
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
              <BaseAlertDialog.Close
                render={
                  <Button ref={cancelRef} disabled={busy}>
                    {cancelLabel}
                  </Button>
                }
              />
              <Button
                variant={tone === "danger" ? "danger" : "primary"}
                loading={busy}
                onClick={confirm}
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
