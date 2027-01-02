import { useId, type ReactNode, type SyntheticEvent } from "react";

import { TypedBefore } from "@/features/changes";
import type { GivenUp } from "@/lib/form-draft";
import { useOnePress } from "@/lib/one-press";
import { useOverdue } from "@/lib/useOverdue";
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
  /**
   * Starts the request, which `pending` then says is on its way. It is called once for each
   * request, however fast the button is pressed twice.
   */
  onSubmit: () => void;
  onClose: () => void;
  /**
   * How many presses have come to nothing without a request, because the person was asked something first
   * and stayed. The next press then counts at once.
   */
  dropped?: number;
  /**
   * What is typed, as `useFormDraft` keeps it. Cancel gives it up. Every other way out, such as
   * Escape or a press beside the dialog, may be a slip, and keeps it.
   */
  draft?: GivenUp;
  /** The fields. */
  children: ReactNode;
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
  dropped = 0,
  draft,
  children,
}: FormDialogProps) {
  const formId = useId();
  // As long as a confirm dialog holds its user, and no longer.
  const overdue = useOverdue(pending, ALERT_DIALOG_PATIENCE_MS);
  const held = pending && !overdue;
  // Once for each request, however fast the button is pressed twice.
  const press = useOnePress(pending, (draft?.ended ?? 0) + dropped);
  const leave = () => {
    // One that takes too long may not have arrived: what was typed is not given up with it.
    if (!overdue) draft?.forget();
    onClose();
  };
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    // Enter in a field asks too, also while the button is busy.
    if (ready) press(onSubmit);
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
          <Button onClick={leave} disabled={held}>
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
        {draft !== undefined && <TypedBefore since={draft.since} />}
        <FormError>{error}</FormError>
      </form>
    </Dialog>
  );
}
