import { useEffect, useId, useState, type ReactNode, type SyntheticEvent } from "react";

import { ALERT_DIALOG_PATIENCE_MS, Button, Dialog, FormError } from "@/ui";

export type FormDialogTone = "default" | "danger";

export interface FormDialogProps {
  title: string;
  description?: ReactNode;
  /** The verb of what the form does: "Create group". */
  submitLabel: string;
  /** `danger` for a form that destroys something. */
  tone?: FormDialogTone;
  /** The request is on its way. */
  pending: boolean;
  /** `false` while the form cannot be sent as it is. */
  ready?: boolean;
  /** A failure that is about no single field of the form. */
  error?: string | null;
  onSubmit: () => void;
  onClose: () => void;
  /** The fields. */
  children: ReactNode;
}

/** True once `busy` has lasted as long as a confirm dialog holds its user. */
function useOverdue(busy: boolean): boolean {
  const [overdue, setOverdue] = useState(false);
  useEffect(() => {
    if (!busy) return;
    const timer = window.setTimeout(() => setOverdue(true), ALERT_DIALOG_PATIENCE_MS);
    return () => {
      window.clearTimeout(timer);
      setOverdue(false);
    };
  }, [busy]);
  return busy && overdue;
}

/**
 * A short form in a dialog: its fields, a failure beside them, Cancel and the action. Its owner
 * shows it for as long as it is needed and closes it after the request succeeded.
 *
 * A request that was sent cannot be called back. So while one is on its way the dialog stays:
 * Cancel, Escape and the close button would look like "it did not happen". If the answer takes
 * too long the dialog lets go, and says that the request may still go through.
 */
export function FormDialog({
  title,
  description,
  submitLabel,
  tone = "default",
  pending,
  ready = true,
  error,
  onSubmit,
  onClose,
  children,
}: FormDialogProps) {
  const formId = useId();
  const overdue = useOverdue(pending);
  const held = pending && !overdue;
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    // Enter in a field asks too, also while the button is busy.
    if (ready && !pending) onSubmit();
  };
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !held) onClose();
      }}
      size="sm"
      title={title}
      description={description}
      footer={
        <>
          {overdue && (
            <p role="status" className="mr-auto min-w-0 flex-1 basis-48 text-sm text-ink-muted">
              This is taking longer than usual. You can close this, but the request may still go
              through.
            </p>
          )}
          <Button onClick={onClose} disabled={held}>
            {overdue ? "Close" : "Cancel"}
          </Button>
          <Button
            type="submit"
            form={formId}
            variant={tone === "danger" ? "danger" : "primary"}
            loading={pending}
            disabled={!ready}
          >
            {submitLabel}
          </Button>
        </>
      }
    >
      <form id={formId} noValidate onSubmit={submit} className="flex flex-col gap-4">
        {children}
        <FormError>{error}</FormError>
      </form>
    </Dialog>
  );
}
