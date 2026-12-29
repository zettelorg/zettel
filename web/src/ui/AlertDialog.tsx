import { AlertDialog as BaseAlertDialog } from "@base-ui/react/alert-dialog";
import { useEffect, useRef, useState, type ReactNode, type Ref } from "react";

import { useControllable } from "../lib/useControllable";
import { useOverdue } from "../lib/useOverdue";
import { Button } from "./Button";
import { cx } from "./cx";
import { FormError } from "./FormError";
import type { DialogOpening } from "./open";
import { overlayFooter, overlayPopup, overlayTitle, overlayViewport, scrim } from "./recipes";
import { showToast } from "./Toast";

export type AlertDialogTone = "default" | "danger";

/** How long an action may run before the dialog lets the user leave it. */
export const ALERT_DIALOG_PATIENCE_MS = 8000;

const DEFAULT_FAILURE = "That did not work. Try again, or cancel.";

export type AlertDialogProps = DialogOpening & {
  /** The question, naming what is about to happen: "Delete 3 pages?" */
  title: ReactNode;
  /** What happens next and whether it can be undone. */
  description: ReactNode;
  /** The verb of the action: "Delete", "Leave workspace". Never "OK". */
  confirmLabel: string;
  cancelLabel?: string;
  /**
   * Runs the action. Return its promise for work that takes time (`() => mutation.mutateAsync()`):
   * the dialog is busy until it settles, closes when it succeeds, and shows the failure and stays
   * open when it rejects. Without a promise, an uncontrolled dialog closes at once and a
   * controlled one is closed by its owner.
   */
  onConfirm: () => unknown;
  /**
   * What to say when the promise rejects, from the error if you can read one. It names the
   * problem and the way out. The default says only that it did not work.
   */
  failureMessage?: (error: unknown) => string;
  /** `danger` colours the confirm button for an action that destroys something. */
  tone?: AlertDialogTone;
  /** Shows the confirm button busy, for work tracked outside the dialog. */
  confirming?: boolean;
  /**
   * Where the focus goes when the dialog closes, asked at that moment. For an action that takes
   * away what had the focus before, such as the row whose menu opened the dialog: without it the
   * focus would land on whatever had it earlier, which can be behind another dialog. `true` is
   * the place where it was.
   */
  finalFocus?: () => HTMLElement | null | true;
  ref?: Ref<HTMLDivElement>;
};

type ConfirmOptions = Pick<
  AlertDialogProps,
  "open" | "defaultOpen" | "onOpenChange" | "onConfirm" | "failureMessage" | "confirming"
>;

/** The dialog's open state, the action in flight and how it ended. */
function useConfirm(options: ConfirmOptions) {
  const { onConfirm, failureMessage = () => DEFAULT_FAILURE } = options;
  const [open, setOpen] = useControllable(
    options.open,
    options.defaultOpen ?? false,
    options.onOpenChange,
  );
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  // Whether the user is still looking at this run of the action. A ref, as only the promise's
  // handlers read it.
  const watching = useRef(false);
  const busy = pending || options.confirming === true;
  const overdue = useOverdue(busy, ALERT_DIALOG_PATIENCE_MS);
  // A dialog closed by its owner, or taken off the page, is no longer watched either: what the
  // action does next is reported by a toast, and an old failure is not there on reopening.
  if (!open && failure !== null) setFailure(null);
  useEffect(() => {
    if (!open) watching.current = false;
    return () => {
      watching.current = false;
    };
  }, [open]);

  const settle = (outcome: { failed: false } | { failed: true; error: unknown }) => {
    setPending(false);
    if (!outcome.failed) {
      if (watching.current) setOpen(false);
      return;
    }
    const message = failureMessage(outcome.error);
    // The user left a slow action: the dialog is gone, so a toast carries the news.
    if (watching.current) setFailure(message);
    else showToast({ title: message, tone: "danger", timeout: 0 });
  };

  return {
    open,
    busy,
    overdue,
    /** Whether the dialog itself runs the action, and so can report how it ends. */
    reports: pending,
    failure,
    /** Escape, Cancel and the trigger. A running action holds the dialog, but not for ever. */
    requestOpen: (next: boolean) => {
      if (busy && !overdue) return;
      watching.current = false;
      setFailure(null);
      setOpen(next);
    },
    confirm: () => {
      setFailure(null);
      watching.current = true;
      let result: unknown;
      try {
        result = onConfirm();
      } catch (error) {
        settle({ failed: true, error });
        return;
      }
      if (!(result instanceof Promise)) {
        // Nothing to wait for. A controlled dialog is closed by its owner.
        if (options.open === undefined) setOpen(false);
        return;
      }
      setPending(true);
      result.then(
        () => settle({ failed: false }),
        (error: unknown) => settle({ failed: true, error }),
      );
    },
  };
}

/**
 * Asks for a decision before something that cannot be taken back. Unlike `Dialog`, a click outside
 * does not dismiss it, and focus starts on Cancel, the choice that loses nothing.
 *
 * The action runs once. While its promise is pending the dialog is busy and cannot be dismissed;
 * after eight seconds it says so and lets the user leave. A failure is shown in the dialog and
 * announced, or raised as a toast if the user has already left.
 */
export function AlertDialog({
  title,
  description,
  confirmLabel,
  cancelLabel = "Cancel",
  tone = "default",
  trigger,
  finalFocus,
  ref,
  ...state
}: AlertDialogProps) {
  const { open, busy, overdue, reports, failure, requestOpen, confirm } = useConfirm(state);
  const cancelRef = useRef<HTMLButtonElement>(null);
  return (
    <BaseAlertDialog.Root open={open} onOpenChange={requestOpen}>
      {trigger !== undefined && <BaseAlertDialog.Trigger render={trigger} />}
      <BaseAlertDialog.Portal>
        {/* Forced, because the shell keeps every screen inside the root of its drawer: Base UI
            then takes a dialog on a screen for a nested one, which gets no backdrop of its own. */}
        <BaseAlertDialog.Backdrop forceRender className={scrim} />
        <BaseAlertDialog.Viewport className={overlayViewport}>
          <BaseAlertDialog.Popup
            ref={ref}
            initialFocus={cancelRef}
            finalFocus={finalFocus}
            className={cx(overlayPopup, "max-w-[25rem]")}
          >
            <div className="px-4.5 pt-4 pb-4">
              <BaseAlertDialog.Title className={overlayTitle}>{title}</BaseAlertDialog.Title>
              <BaseAlertDialog.Description className="mt-1.5 text-sm text-pretty text-ink-muted">
                {description}
              </BaseAlertDialog.Description>
              <FormError className="mt-3">{failure}</FormError>
              <p role="status" className={overdue ? "mt-3 text-sm text-ink-muted" : "sr-only"}>
                {overdue && "This is taking longer than usual. You can close this and carry on."}
                {/* Only a dialog that runs the action itself can keep this promise. */}
                {overdue && reports && " You will be told if it fails."}
              </p>
            </div>
            <footer className={overlayFooter}>
              <BaseAlertDialog.Close
                render={
                  <Button ref={cancelRef} disabled={busy && !overdue}>
                    {overdue ? "Close" : cancelLabel}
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
